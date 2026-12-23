//! Paths are relative to the granted folder. Native adapters retain the actual provider handles.
use crate::TextKey;
use datalith_core::file_types::FileKind;
use datalith_core::links::{normalized_target, qualified_target};
use std::path::Path;

/// One row of the directory tree, in display order.
#[derive(uniffi::Record, Debug, Clone)]
pub struct Entry {
    pub path: String,
    pub parent: String,
    pub title: String,
    pub icon: String,
    pub folder: bool,
    pub readable: bool,
}

/// Include implicit directories (embedded documents) and empty ones (provider folders).
#[uniffi::export]
#[must_use]
pub fn file_tree(files: Vec<String>, folders: Vec<String>) -> Vec<Entry> {
    let mut dirs: std::collections::BTreeSet<_> = folders.into_iter().collect();
    for file in &files {
        for parent in Path::new(file)
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            dirs.insert(parent.to_string_lossy().into_owned());
        }
    }
    let mut entries: Vec<_> = dirs
        .into_iter()
        .map(|p| entry(p, true))
        .chain(files.into_iter().map(|p| entry(p, false)))
        .collect();
    entries.sort_by_cached_key(|e| (!e.folder, e.title.to_lowercase()));
    entries
}

pub fn entry(path: String, folder: bool) -> Entry {
    let p = Path::new(&path);
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let icon = if folder {
        "folder"
    } else {
        match FileKind::for_path(p) {
            Some(FileKind::Markdown) => "note",
            Some(FileKind::TodoTxt) => "todo",
            Some(FileKind::Base) => "base",
            Some(FileKind::Image) => "image",
            None => "file",
        }
    };
    let title = if icon == "note" {
        qualified_target(&name)
    } else {
        name.into_owned()
    };
    let parent = p
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .to_string_lossy()
        .into_owned();
    Entry {
        path,
        parent,
        title,
        icon: icon.to_owned(),
        folder,
        readable: matches!(icon, "note" | "todo" | "base"),
    }
}

pub fn link_names(current: &str, target: &str) -> Option<(String, Option<String>)> {
    use datalith_vault::path::resolve_relative_link;
    use percent_encoding::percent_decode_str;

    let safe = |path: &str| {
        !path.is_empty()
            && !path.contains(['\\', '\0'])
            && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
    };
    if !safe(current) || target.trim_start().starts_with(['/', '\\']) {
        return None;
    }
    let raw = normalized_target(target);
    let name = percent_decode_str(&raw)
        .decode_utf8()
        .ok()?
        .replace('\\', "/");
    if name.is_empty() || name.contains('\0') {
        return None;
    }
    // Track depth before normalization so two excess ".." cannot cancel each other.
    name.split('/')
        .try_fold(current.matches('/').count(), |depth, part| match part {
            "." | "" => Some(depth),
            ".." => depth.checked_sub(1),
            _ => depth.checked_add(1),
        })?;
    let local = resolve_relative_link(Path::new(current), &name, Path::new(""))?;
    if !safe(local.to_str()?) {
        return None;
    }
    Some((local.to_str()?.to_owned(), safe(&name).then_some(name)))
}

/// Resolve against known files only. Ambiguous names cannot pick an arbitrary document.
#[uniffi::export]
#[must_use]
pub fn link_path(files: &[String], current: &str, target: &str) -> Option<String> {
    LinkPaths::new(files.iter().map(String::as_str)).resolve(current, target)
}

// Index only comparison keys. Always return the original, byte-distinct path.
#[derive(Default)]
pub struct LinkPaths(std::collections::HashMap<String, Vec<(String, String)>>);

fn link_key(name: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(name)
        .to_ascii_lowercase()
}

impl LinkPaths {
    pub(crate) fn new<'a>(files: impl Iterator<Item = &'a str>) -> Self {
        let mut paths = Self::default();
        for path in files.filter(|path| crate::storage::validate(path).is_ok()) {
            paths.insert(path, path);
            let file = Path::new(path);
            if FileKind::for_path(file).is_some() {
                paths.insert(&file.with_extension("").to_string_lossy(), path);
            }
        }
        paths
    }

    fn insert(&mut self, alias: &str, path: &str) {
        let key = link_key(alias);
        let name = key.rsplit('/').next().unwrap_or_default();
        self.0
            .entry(name.to_owned())
            .or_default()
            .push((key, path.to_owned()));
    }

    pub(crate) fn resolve(&self, current: &str, target: &str) -> Option<String> {
        match self.matches(current, target).as_slice() {
            [path] => Some((*path).to_owned()),
            _ => None,
        }
    }

    pub(crate) fn matches(&self, current: &str, target: &str) -> Vec<&str> {
        let Some((local, fallback)) = link_names(current, target) else {
            return Vec::new();
        };
        let local = link_key(&local);
        let Some(candidates) = self.0.get(local.rsplit('/').next().unwrap_or_default()) else {
            return Vec::new();
        };
        let nearby = candidates.iter().any(|(key, _)| *key == local);
        let fallback = fallback.as_deref().map(link_key);
        let matches: Vec<_> = candidates
            .iter()
            .filter(|(key, _)| {
                if nearby {
                    *key == local
                } else {
                    fallback
                        .as_ref()
                        .is_some_and(|name| Path::new(key).ends_with(name))
                }
            })
            .map(|(_, path)| path.as_str())
            .collect();
        if matches.len() > 1 && Path::new(&local).extension().is_none() {
            let mut notes = matches
                .iter()
                .copied()
                .filter(|path| FileKind::for_path(Path::new(path)) == Some(FileKind::Markdown));
            if let (Some(note), None) = (notes.next(), notes.next()) {
                return vec![note];
            }
        }
        matches
    }
}

pub const fn refused_name_character(c: char) -> bool {
    c.is_control() || matches!(c, '/' | '\\' | '"' | '*' | ':' | '<' | '>' | '?' | '|')
}

/// Existing provider names need only the character check, without trimming.
#[uniffi::export]
#[must_use]
pub fn has_refused_name_character(name: &str) -> bool {
    name.contains(refused_name_character)
}

/// Explain the first refusal before preparing a typed name for creation or rename.
#[uniffi::export]
#[must_use]
pub fn invalid_name_text(name: &str) -> Option<String> {
    if let Some(bad) = name.chars().find(|&c| refused_name_character(c)) {
        return Some(if bad.is_control() {
            "A name cannot contain a control character.".to_owned()
        } else {
            format!("A name cannot contain “{bad}”.")
        });
    }
    let typed = name.trim_start();
    Some(
        if typed.is_empty() {
            "Enter a name."
        } else if typed.starts_with('.') {
            "A name cannot start with a dot."
        } else if typed.ends_with('.') {
            "A name cannot end with a dot."
        } else if typed.ends_with(char::is_whitespace) {
            "A name cannot end with a space."
        } else {
            return None;
        }
        .to_owned(),
    )
}

pub fn name_key(path: &str) -> String {
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    nfc.normalize(
        &nfc.normalize(path)
            .to_lowercase()
            .to_uppercase()
            .to_lowercase(),
    )
    .into_owned()
}

pub fn check_destination(entries: &[Entry], path: &str) -> Result<(), crate::VaultError> {
    crate::storage::validate(path)?;
    let key = name_key(path);
    if entries.iter().any(|entry| name_key(&entry.path) == key) {
        return Err(crate::VaultError::Conflict);
    }
    Ok(())
}

/// A single safe child name, with the appropriate extension for the creation menu.
#[uniffi::export]
#[must_use]
pub fn child_name(kind: TextKey, input: &str) -> Option<String> {
    if invalid_name_text(input).is_some() {
        return None;
    }
    let name = input.trim_start();
    let ext = match kind {
        TextKey::NewNote => ".md",
        TextKey::NewTasks => ".todotxt",
        TextKey::NewBase => ".base",
        TextKey::NewFolder => "",
        _ => return None,
    };
    Some(if name.to_lowercase().ends_with(ext) {
        name.to_owned()
    } else {
        format!("{name}{ext}")
    })
}
