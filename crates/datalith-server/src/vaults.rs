//! Vault listing and note writing: the domain logic behind the API handlers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::error::ApiError;
use datalith_vault::path::{resolve_vault_id, unique_path};
use datalith_vault::{clip, file_ops};

/// A vault advertised to clients: its display name and absolute path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vault {
    pub name: String,
    pub path: PathBuf,
}

/// Writes a Markdown note with YAML frontmatter into the requested vault
/// and returns its path relative to the vault root.
pub(crate) fn write_note(
    vaults: &[Vault],
    vault_id: &str,
    name: &str,
    folder: Option<&str>,
    properties: &BTreeMap<String, String>,
    content: &str,
) -> Result<String, ApiError> {
    let vault = resolve_vault(vault_id, vaults)
        .ok_or_else(|| ApiError::not_found(format!("Unknown vault: {vault_id}")))?;

    datalith_vault::source::ensure_writable(&vault.path)
        .map_err(|error| ApiError::forbidden(error.to_string()))?;
    let name = sanitize_name(name)?;
    let folder = sanitize_folder(folder)?;

    let document = clip::note_document(properties, content);

    let directory = match &folder {
        Some(folder) => {
            let directory = vault.path.join(folder);
            std::fs::create_dir_all(&directory)
                .map_err(|error| ApiError::internal(format!("Failed to create folder: {error}")))?;
            directory
        }
        None => vault.path.clone(),
    };

    let file_name = clip::note_file_name(&name);
    let target = unique_path(&directory, &file_name);
    file_ops::update(&target, &document)
        .map_err(|error| ApiError::internal(format!("Failed to write note: {error}")))?;

    let relative = target
        .strip_prefix(&vault.path)
        .unwrap_or(&target)
        .to_string_lossy()
        .replace('\\', "/");
    Ok(relative)
}

fn resolve_vault<'a>(vault_id: &str, vaults: &'a [Vault]) -> Option<&'a Vault> {
    let path = resolve_vault_id(vault_id, vaults.iter().map(|vault| &vault.path))?;
    vaults.iter().find(|vault| vault.path == path)
}

fn sanitize_name(raw: &str) -> Result<String, ApiError> {
    clip::sanitize_name(raw).map_err(ApiError::bad_request)
}

fn sanitize_folder(raw: Option<&str>) -> Result<Option<PathBuf>, ApiError> {
    clip::sanitize_folder(raw).map_err(ApiError::bad_request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_vault_rejects_api_writes_before_creating_folders() {
        let path = datalith_vault::testing::DOCUMENTATION.root();
        let vaults = [Vault {
            name: "Documentation".into(),
            path: path.clone(),
        }];
        let error = write_note(
            &vaults,
            &path.to_string_lossy(),
            "Note",
            Some("new-folder"),
            &BTreeMap::new(),
            "content",
        )
        .unwrap_err();
        assert_eq!(error.status, 403);
        assert!(!path.exists());
    }

    #[test]
    fn names_reject_separators_and_traversal() {
        for bad in ["", "   ", "..", ".", "a/b", "a\\b", " ./x "] {
            assert!(sanitize_name(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn names_munge_invalid_characters() {
        assert_eq!(sanitize_name("My: Note?").unwrap(), "My  Note");
        assert_eq!(sanitize_name("  Spaced  ").unwrap(), "Spaced");
        assert_eq!(sanitize_name("Note.md").unwrap(), "Note.md");
        assert_eq!(sanitize_name("...hidden").unwrap(), "hidden");
        assert_eq!(sanitize_name("trailing. ").unwrap(), "trailing");
    }

    #[test]
    fn folders_reject_traversal_absolutes_and_hidden() {
        for bad in [
            Some("../evil"),
            Some("a/../b"),
            Some("/absolute"),
            Some("C:\\tmp"),
            Some(".hidden"),
            Some("notes/.secret"),
        ] {
            assert!(sanitize_folder(bad).is_err(), "{bad:?} must be rejected");
        }
        assert_eq!(sanitize_folder(None).unwrap(), None);
        assert_eq!(sanitize_folder(Some("")).unwrap(), None);
        assert_eq!(
            sanitize_folder(Some("Clips/Web")).unwrap(),
            Some(PathBuf::from("Clips").join("Web"))
        );
    }
}
