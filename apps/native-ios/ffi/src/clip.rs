//! Root-folder variant of crates/datalith-server/src/vaults.rs::write_note.
//! The default property names come from datalith-clipper/src/lib/templates.ts.
use std::io::{ErrorKind, Write as _};
use std::path::Path;

use crate::VaultError;

#[derive(uniffi::Record)]
pub struct Clip {
    pub title: String,
    pub source: String,
    pub author: String,
    pub created: String,
    pub description: String,
    pub image: String,
    pub content: String,
}

fn filename(raw: &str) -> Result<String, VaultError> {
    let error = |message: &str| VaultError::File {
        message: message.into(),
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(error("Note name must not be empty"));
    }
    if matches!(trimmed, "." | "..") || trimmed.contains(['/', '\\']) {
        return Err(error("Note name must not contain path separators"));
    }
    let munged = trimmed.replace(|c: char| c.is_control() || "<>:\"|?*".contains(c), " ");
    let name = munged
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim();
    if name.is_empty() {
        return Err(error("Note name must contain visible characters"));
    }
    Ok(if name.to_ascii_lowercase().ends_with(".md") {
        name.to_owned()
    } else {
        format!("{name}.md")
    })
}

/// Creates the complete note without opening a catalog or overwriting another clip.
/// # Errors
/// Returns an error for an invalid title or a directory that cannot receive the note.
#[uniffi::export]
pub fn save_clip(root: &str, clip: Clip) -> Result<String, VaultError> {
    let root = Path::new(root);
    datalith_vault::source::ensure_writable(root)?;
    let name = filename(&clip.title)?;
    // The server iterates its BTreeMap in lexicographic order.
    let properties = [
        ("author".into(), clip.author),
        ("created".into(), clip.created),
        ("description".into(), clip.description),
        ("image".into(), clip.image),
        ("source".into(), clip.source),
        ("tags".into(), "clips".into()),
        ("title".into(), clip.title),
    ];
    let document = datalith_core::markdown::build_note_document(&properties, &clip.content);
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    file.write_all(document.as_bytes())?;
    // Same "name 1.ext" numbering as datalith_vault::path::unique_path, with
    // exclusive publication because multiple share extensions can save concurrently.
    let (stem, extension) = name.rsplit_once('.').ok_or(VaultError::InvalidPath)?;
    for number in 0..=u64::MAX {
        let candidate = if number == 0 {
            name.clone()
        } else {
            format!("{stem} {number}.{extension}")
        };
        match file.persist_noclobber(root.join(&candidate)) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => file = error.file,
            Err(error) => return Err(error.error.into()),
        }
    }
    Err(VaultError::File {
        message: "No available filename".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_server_document_and_collision_suffix() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root_str = root.path().to_str().ok_or(VaultError::InvalidPath)?;
        let clip = || Clip {
            title: "Hello: World?".into(),
            source: "https://example.com/article".into(),
            author: String::new(),
            created: "2026-01-02T03:04:05.000Z".into(),
            description: String::new(),
            image: String::new(),
            content: "Body text.".into(),
        };
        let name = save_clip(root_str, clip())?;
        anyhow::ensure!(name == "Hello  World.md");
        // Captured by calling datalith-server's write_note with these properties and no folder.
        anyhow::ensure!(
            std::fs::read_to_string(root.path().join(name))?
                == include_str!("tests/fixtures/clipper-note.md")
        );
        anyhow::ensure!(save_clip(root_str, clip())? == "Hello  World 1.md");
        anyhow::ensure!(filename("Note.MD")? == "Note.MD");
        for bad in ["../bad", "sub/file", "...", "a\\b", " "] {
            anyhow::ensure!(filename(bad).is_err());
        }
        Ok(())
    }
}
