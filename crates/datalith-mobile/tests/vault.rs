#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]

use datalith_mobile::{DocumentInfo, DocumentProvider, MobileVault, TextKey, VaultError};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

struct Directory(PathBuf);

fn unavailable(_: std::io::Error) -> VaultError {
    VaultError::Unavailable
}

impl DocumentProvider for Directory {
    fn list(&self) -> Result<Vec<DocumentInfo>, VaultError> {
        let mut pending = vec![self.0.clone()];
        let mut items = Vec::new();
        while let Some(dir) = pending.pop() {
            for item in fs::read_dir(dir).map_err(unavailable)? {
                let item = item.map_err(unavailable)?.path();
                if item.file_name().unwrap().to_string_lossy().starts_with('.') {
                    continue;
                }
                let folder = item.is_dir();
                items.push(DocumentInfo {
                    path: item
                        .strip_prefix(&self.0)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    folder,
                });
                if folder {
                    pending.push(item);
                }
            }
        }
        Ok(items)
    }

    fn read(&self, path: String) -> Result<Vec<u8>, VaultError> {
        fs::read(self.0.join(path)).map_err(unavailable)
    }

    fn write(&self, path: String, expected: Vec<u8>, data: Vec<u8>) -> Result<(), VaultError> {
        if self.read(path.clone())? != expected {
            return Err(VaultError::Conflict);
        }
        fs::write(self.0.join(path), data).map_err(unavailable)
    }

    fn create(&self, path: String, folder: bool, data: Vec<u8>) -> Result<(), VaultError> {
        let path = self.0.join(path);
        if folder {
            fs::create_dir(path)
        } else {
            fs::File::create_new(path).and_then(|mut f| f.write_all(&data))
        }
        .map_err(unavailable)
    }

    fn rename(&self, from: String, to: String) -> Result<(), VaultError> {
        if self.0.join(&to).exists() {
            return Err(VaultError::Conflict);
        }
        fs::rename(self.0.join(from), self.0.join(to)).map_err(unavailable)
    }

    fn delete(&self, path: String) -> Result<(), VaultError> {
        let path = self.0.join(path);
        if path.is_dir() {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
        .map_err(unavailable)
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mobile-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir
}

fn open(dir: &Path, read_only: bool) -> MobileVault {
    MobileVault::new(Box::new(Directory(dir.to_owned())), read_only)
}

#[test]
fn guarded_document_access() {
    let dir = scratch("grant");
    let vault = open(&dir, false);
    let path = vault.create_item("", TextKey::NewNote, "A B").unwrap();
    assert_eq!(vault.entries().unwrap().first().unwrap().path, path);
    vault.save(path.clone(), String::new(), "one").unwrap();
    let expected = vault.read_text(path.clone()).unwrap();
    fs::write(dir.join(&path), "two").unwrap();
    assert!(matches!(
        vault.save(path.clone(), expected, "draft"),
        Err(VaultError::Conflict)
    ));
    assert!(vault.create_item("", TextKey::NewNote, "A B").is_err());
    assert!(
        open(&dir, true)
            .save(path.clone(), "two".into(), "draft")
            .is_err()
    );
    assert_eq!(vault.read_text(path).unwrap(), "two");
    for invalid in ["/tmp", "../out", "a/../b", "a\\b", ".datalith", "a//b"] {
        assert!(
            vault
                .create_item(invalid, TextKey::NewNote, "unsafe")
                .is_err()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
