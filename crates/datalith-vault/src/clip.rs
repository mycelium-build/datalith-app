//! The Clipper's notes: names, folders and the note document a clip becomes.
//!
//! One format for every clip: the desktop's local server writes the browser Clipper's notes with
//! it (`datalith-server`), and the mobile share-in flows write theirs with it (architecture §11,
//! decision 15). The default properties are the Clipper's (`datalith-clipper`, `templates.ts`).

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use datalith_core::markdown::build_note_document;
use time::{OffsetDateTime, UtcOffset};

use crate::path::unique_path;
use crate::source;

/// The tag every clip carries, as the Clipper's default template sets it.
pub const CLIP_TAG: &str = "clips";
/// The longest title taken from a clip's first line, in characters.
const TITLE_CHARS: usize = 60;

fn munge_name_characters(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            c if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') => ' ',
            c => c,
        })
        .collect()
}

/// A note's file name from the name a clip was given: characters no file system takes become
/// spaces, and dots and spaces at either end go.
///
/// # Errors
/// The name is empty, holds a path separator, or has no visible character left.
pub fn sanitize_name(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Note name must not be empty");
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("Note name must not contain path separators");
    }
    let cleaned = munge_name_characters(trimmed)
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim()
        .to_owned();
    if cleaned.is_empty() {
        return Err("Note name must contain visible characters");
    }
    Ok(cleaned)
}

/// The vault-relative folder a clip goes to; `None` is the root.
///
/// # Errors
/// The folder is absolute, climbs out of the vault, or names a hidden folder.
pub fn sanitize_folder(raw: Option<&str>) -> Result<Option<PathBuf>, &'static str> {
    let Some(raw) = raw.map(str::trim).filter(|folder| !folder.is_empty()) else {
        return Ok(None);
    };
    if raw.starts_with('/') || raw.starts_with('\\') || Path::new(raw).is_absolute() {
        return Err("Folder must be a relative path");
    }
    let mut chars = raw.chars();
    let first = chars.next();
    let second = chars.next();
    if second == Some(':') && first.is_some_and(|c| c.is_ascii_alphabetic()) {
        return Err("Folder must be a relative path");
    }
    let mut folder = PathBuf::new();
    for segment in raw.split(['/', '\\']) {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." {
            return Err("Folder must not contain '.' or '..' segments");
        }
        if segment.starts_with('.') {
            return Err("Folder must not contain hidden folders");
        }
        let cleaned = munge_name_characters(segment).trim().to_owned();
        if !cleaned.is_empty() {
            folder.push(cleaned);
        }
    }
    Ok((!folder.as_os_str().is_empty()).then_some(folder))
}

/// The file name of a note named `name`: `.md` is added unless it is there.
#[must_use]
pub fn note_file_name(name: &str) -> String {
    if name.to_ascii_lowercase().ends_with(".md") {
        name.to_owned()
    } else {
        format!("{name}.md")
    }
}

/// A note document: the properties as front matter, in key order, then the content.
#[must_use]
pub fn note_document(properties: &BTreeMap<String, String>, content: &str) -> String {
    let list: Vec<(String, String)> = properties
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    build_note_document(&list, content)
}

/// What another app shared, as the share-in flows receive it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shared {
    /// The shared text (a selection, a page's text, a link alone).
    pub text: String,
    /// The share's subject or the page's title.
    pub subject: Option<String>,
    /// The page's address, when the sharing app gave it apart from the text.
    pub url: Option<String>,
    pub author: String,
    pub description: String,
    pub image: String,
}

/// A clip ready to be shown and saved: the title to edit, the note's body and properties.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub title: String,
    pub body: String,
    /// The address the clip came from: the `source` property.
    pub source: Option<String>,
    pub author: String,
    pub description: String,
    pub image: String,
    /// When it was clipped, as the Clipper writes it (`Date.toISOString()`): the `created`
    /// property.
    pub created: String,
}

/// The clip of what another app shared, at `now`, as the Android share-in flow made it.
///
/// The title is the subject, else the first line (60 characters at most), else "Clip" and the
/// local time; a link in the text becomes a Markdown link labelled with the subject or the site's
/// host, with the rest of the text below.
#[must_use]
pub fn clip(shared: &Shared, now: OffsetDateTime) -> Clip {
    let text = shared.text.as_str();
    let subject = shared
        .subject
        .as_deref()
        .and_then(|subject| subject.lines().next())
        .map(str::trim)
        .filter(|line| !line.is_empty());
    // The address, and the text without it.
    let found = shared
        .url
        .as_deref()
        .filter(|url| host(url).is_some())
        .map(|url| {
            let rest = text.split_once(url).map_or_else(
                || text.to_owned(),
                |(before, after)| format!("{before}{after}"),
            );
            (url.to_owned(), rest)
        })
        .or_else(|| {
            find_url(text).map(|(url, before, after)| (url.to_owned(), format!("{before}{after}")))
        })
        .filter(|(url, _)| host(url).is_some());
    let first_line = text.lines().next().unwrap_or_default().trim();
    let title = subject.map_or_else(
        || {
            let line: String = first_line.chars().take(TITLE_CHARS).collect();
            if line.trim().is_empty() {
                format!("Clip {}", local_stamp(now))
            } else {
                line
            }
        },
        str::to_owned,
    );
    let body = match &found {
        None => text.to_owned(),
        Some((url, rest)) => {
            let label = subject
                .map(str::to_owned)
                .or_else(|| host(url))
                .unwrap_or_default()
                .replace('\\', "\\\\")
                .replace('[', "\\[")
                .replace(']', "\\]");
            let link = format!("[{label}]({})", url.replace('(', "%28").replace(')', "%29"));
            let rest = rest.trim();
            if rest.is_empty() {
                link
            } else {
                format!("{link}\n\n{rest}")
            }
        }
    };
    Clip {
        title,
        body,
        source: found.map(|(url, _)| url),
        author: shared.author.clone(),
        description: shared.description.clone(),
        image: shared.image.clone(),
        created: iso_utc(now),
    }
}

/// The Clipper's properties of `clip`, saved with the title `title`.
#[must_use]
pub fn properties(clip: &Clip, title: &str) -> BTreeMap<String, String> {
    [
        ("author", clip.author.as_str()),
        ("created", clip.created.as_str()),
        ("description", clip.description.as_str()),
        ("image", clip.image.as_str()),
        ("source", clip.source.as_deref().unwrap_or_default()),
        ("tags", CLIP_TAG),
        ("title", title.trim()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect()
}

/// Writes `clip` as a new note named `title` in `folder` of the vault at `root`.
///
/// `root` is a folder or a provider mount. The folder is created; no other note is replaced: a
/// taken name gets the vault's " 1" numbering. Returns the note's vault-relative path.
///
/// # Errors
/// The title or folder is refused (`InvalidInput`), or the vault cannot be written.
pub fn save(root: &Path, folder: &str, title: &str, clip: &Clip) -> io::Result<String> {
    let invalid = |reason: &str| io::Error::new(ErrorKind::InvalidInput, reason.to_owned());
    source::ensure_writable(root)?;
    let name = note_file_name(&sanitize_name(title).map_err(invalid)?);
    // Refuses what no folder of the vault may be ('..', hidden, absolute).
    sanitize_folder(Some(folder)).map_err(invalid)?;
    let mut directory = root.to_path_buf();
    // A folder the vault already has is kept as it is named (`What's next?`, picked from the
    // list); only a folder to create is named as every file system takes it.
    for segment in folder.split(['/', '\\']).map(str::trim) {
        if segment.is_empty() {
            continue;
        }
        let part = if source::is_dir(&directory.join(segment)) {
            segment.to_owned()
        } else {
            munge_name_characters(segment).trim().to_owned()
        };
        if part.is_empty() {
            continue;
        }
        directory.push(part);
        if !source::is_dir(&directory)
            && let Err(error) = source::create_dir(&directory)
            // Another clip may have made it meanwhile.
            && !source::is_dir(&directory)
        {
            return Err(error);
        }
    }
    let document = note_document(&properties(clip, title), &clip.body);
    // Exclusive creation: two share-in flows can save the same name at once.
    for _ in 0..1000 {
        let target = unique_path(&directory, &name);
        match source::save_version(&target, None, document.as_bytes()) {
            Ok(()) => {
                return Ok(target
                    .strip_prefix(root)
                    .unwrap_or(&target)
                    .to_string_lossy()
                    .replace('\\', "/"));
            }
            Err(_) if source::exists(&target) => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "No available file name",
    ))
}

/// The folders a clip can go to in the vault at `root`: `""` (the root) first, then every folder
/// that is not hidden, depth first, in name order.
#[must_use]
pub fn folders(root: &Path) -> Vec<String> {
    fn walk(root: &Path, directory: &Path, out: &mut Vec<String>) {
        let Ok(mut children) = source::read_dir(directory) else {
            return;
        };
        children.sort_by_key(|child| {
            child
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
        });
        for child in children {
            let hidden = child
                .file_name()
                .is_none_or(|name| name.to_string_lossy().starts_with('.'));
            if hidden || !source::is_dir(&child) {
                continue;
            }
            if let Ok(relative) = child.strip_prefix(root) {
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
            walk(root, &child, out);
        }
    }
    let mut out = vec![String::new()];
    walk(root, root, &mut out);
    out
}

/// `now` as the Clipper's `created` value: UTC with milliseconds (`2026-01-02T03:04:05.000Z`).
#[must_use]
pub fn iso_utc(now: OffsetDateTime) -> String {
    let utc = now.to_offset(UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.millisecond()
    )
}

/// `now` in its own offset, as the fallback title shows it: `2026-12-04 10.30`.
fn local_stamp(now: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute()
    )
}

/// The host of an `http` or `https` address.
fn host(url: &str) -> Option<String> {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        url.get(8..)?
    } else if lower.starts_with("http://") {
        url.get(7..)?
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

/// The first `http(s)://` address in `text`, with the text before and after it.
fn find_url(text: &str) -> Option<(&str, &str, &str)> {
    // ASCII lowercasing keeps every byte offset.
    let lower = text.to_ascii_lowercase();
    let start = [lower.find("https://"), lower.find("http://")]
        .into_iter()
        .flatten()
        .min()?;
    let (before, from) = text.split_at_checked(start)?;
    let length = from
        .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
        .unwrap_or(from.len());
    let (url, after) = from.split_at_checked(length)?;
    Some((url, before, after))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    /// 2026-12-04 10:30:05.250 at UTC+1.
    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp_nanos(1_796_376_605_250_000_000)
            .unwrap()
            .to_offset(UtcOffset::from_hms(1, 0, 0).unwrap())
    }

    #[test]
    fn a_shared_link_becomes_a_labelled_link_and_the_source() {
        let now = now();
        let shared = Shared {
            text: "Read this https://example.com/a(b) now".into(),
            ..Shared::default()
        };
        let clip = clip(&shared, now);
        assert_eq!(clip.title, "Read this https://example.com/a(b) now");
        assert_eq!(
            clip.body,
            "[example.com](https://example.com/a%28b%29)\n\nRead this  now"
        );
        assert_eq!(clip.source.as_deref(), Some("https://example.com/a(b)"));
        assert_eq!(clip.created, "2026-12-04T09:30:05.250Z");

        let titled = Shared {
            text: "https://example.com".into(),
            subject: Some("A [page]\nsecond".into()),
            ..Shared::default()
        };
        let clip = super::clip(&titled, now);
        assert_eq!(clip.title, "A [page]");
        assert_eq!(clip.body, "[A \\[page\\]](https://example.com)");

        let empty = super::clip(&Shared::default(), now);
        assert_eq!(empty.title, "Clip 2026-12-04 10.30");
        assert_eq!(empty.source, None);
    }

    #[test]
    fn saves_with_numbering_and_folders() {
        let root = tempfile::tempdir().unwrap();
        let clip = Clip {
            title: String::new(),
            body: "Body".into(),
            source: None,
            author: String::new(),
            description: String::new(),
            image: String::new(),
            created: "2026-01-02T03:04:05.000Z".into(),
        };
        assert_eq!(
            save(root.path(), "Clips/Web", "A: b", &clip).unwrap(),
            "Clips/Web/A  b.md"
        );
        assert_eq!(
            save(root.path(), "Clips/Web", "A: b", &clip).unwrap(),
            "Clips/Web/A  b 1.md"
        );
        assert_eq!(folders(root.path()), ["", "Clips", "Clips/Web"]);
        assert!(save(root.path(), "../out", "x", &clip).is_err());
        assert!(save(root.path(), "", "a/b", &clip).is_err());
    }
}

#[cfg(test)]
mod save_tests {
    use super::{Clip, save};

    fn clip() -> Clip {
        Clip {
            title: "Page".to_owned(),
            body: "Body".to_owned(),
            source: None,
            author: String::new(),
            description: String::new(),
            image: String::new(),
            created: "2026-01-02T03:04:05.000Z".to_owned(),
        }
    }

    #[test]
    fn an_existing_folder_is_kept_as_it_is_named() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = dir.path();
        std::fs::create_dir_all(root.join("What's next?/Ideas: new"))
            .unwrap_or_else(|error| panic!("{error}"));
        let saved = save(root, "What's next?/Ideas: new", "Page", &clip())
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(saved, "What's next?/Ideas: new/Page.md");
        assert!(!root.join("What's next").exists());
        // A new folder under it is named as the file system takes it.
        let saved = save(root, "What's next?/Later?", "Page", &clip())
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(saved, "What's next?/Later/Page.md");
        assert!(save(root, "What's next?/../x", "Page", &clip()).is_err());
    }
}
