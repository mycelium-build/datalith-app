#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]

use datalith_mobile::{InboxError, InboxSource, ensure_inbox_folders_toml, inbox_folders};
use std::fs;
use std::path::{Path, PathBuf};

struct Grant(PathBuf);

impl InboxSource for Grant {
    fn read_folders_toml(&self, path: String) -> Result<Option<Vec<u8>>, InboxError> {
        let file = self.0.join(path);
        if file != self.0.join(".datalith/folders.toml") {
            return Err(InboxError::Unavailable);
        }
        match fs::read(file) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(InboxError::Unavailable),
        }
    }

    fn is_folder(&self, path: String) -> Result<bool, InboxError> {
        if !datalith_vault::incoming::safe_relative(&path) {
            return Err(InboxError::Unavailable);
        }
        Ok(self.0.join(path).is_dir())
    }
}

fn destinations(root: &Path) -> Result<Vec<String>, InboxError> {
    inbox_folders(Box::new(Grant(root.to_owned())))
}

#[test]
fn inbox_destinations_use_stable_rules_and_existing_folders() {
    let root = std::env::temp_dir().join(format!("mobile-inbox-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let rules = root.join(".datalith/folders.toml");
    for channel in ["dev", "preview"] {
        let directory = root.join(".datalith").join(channel);
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("folders.toml"),
            "[[purpose]]\npath='.'\ninbox=true",
        )
        .unwrap();
    }
    assert_eq!(destinations(&root).unwrap(), Vec::<String>::new());
    assert!(!rules.exists());
    fs::create_dir_all(root.join("Notes/À trier")).unwrap();
    fs::create_dir(root.join("Archive")).unwrap();
    fs::write(root.join("File.md"), "note").unwrap();
    let content = r#"
        [[purpose]]
        path = "."
        inbox = true
        [[purpose]]
        path = "Notes/À trier"
        inbox = true
        [[purpose]]
        path = 'Notes\À trier'
        inbox = true
        [[purpose]]
        path = "Archive"
        inbox = true
        [[purpose]]
        path = "Archive"
        text = "Previous years"
        [[purpose]]
        path = ".datalith"
        inbox = true
        [[purpose]]
        path = "File.md"
        inbox = true
    "#;
    fs::write(&rules, content).unwrap();
    assert_eq!(destinations(&root).unwrap(), ["", "Notes/À trier"]);
    fs::remove_dir(root.join("Notes/À trier")).unwrap();
    assert_eq!(destinations(&root).unwrap(), [""]);
    assert_eq!(fs::read_to_string(&rules).unwrap(), content);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn inbox_errors_distinguish_bad_rules_from_unavailable_storage() {
    let root = std::env::temp_dir().join(format!("mobile-bad-inbox-{}", std::process::id()));
    let rules = root.join(".datalith/folders.toml");
    fs::create_dir_all(&rules).unwrap();
    assert_eq!(destinations(&root), Err(InboxError::Unavailable));
    fs::remove_dir(&rules).unwrap();
    for invalid in [
        &[0xff][..],
        b"[[purpose]",
        b"[[purpose]]\npath='.'\ninbox=true\n[[purpose]]\npath='../outside'",
        b"[[purpose]]\npath='/outside'\ninbox=true",
    ] {
        fs::write(&rules, invalid).unwrap();
        assert_eq!(destinations(&root), Err(InboxError::Invalid));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn register_inbox_from_missing_empty_and_populated_rules() {
    for existing in [None, Some(Vec::new())] {
        let result = ensure_inbox_folders_toml(existing, "Inbox").unwrap();
        let content = String::from_utf8(result).unwrap();
        let entries = datalith_vault::purposes::parse(&content, Path::new(".")).unwrap();
        assert!(entries.get("Inbox").unwrap().inbox);
    }
    let rules = b"[[purpose]]\npath='Archive'\ntext='Old'\n[[purpose]]\npath='Inbox'\ntext='New'\nexclude=true";
    let result = ensure_inbox_folders_toml(Some(rules.to_vec()), "Inbox").unwrap();
    let content = String::from_utf8(result).unwrap();
    let entries = datalith_vault::purposes::parse(&content, Path::new(".")).unwrap();
    let incoming = entries.get("Inbox").unwrap();
    assert!(incoming.inbox && incoming.exclude);
    assert_eq!(incoming.text, "New");
    assert_eq!(entries.get("Archive").unwrap().text, "Old");
}

#[test]
fn register_inbox_rejects_invalid_bytes_rules_and_paths() {
    for bytes in [
        vec![0xff],
        b"[[purpose]".to_vec(),
        b"[[purpose]]\npath='/outside'".to_vec(),
    ] {
        assert_eq!(
            ensure_inbox_folders_toml(Some(bytes), "Inbox"),
            Err(InboxError::Invalid)
        );
    }
    for folder in ["", ".hidden", "../outside", "A/.private"] {
        assert_eq!(
            ensure_inbox_folders_toml(None, folder),
            Err(InboxError::Invalid)
        );
    }
}
