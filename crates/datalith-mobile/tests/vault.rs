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

use datalith_mobile::{IndexState, MobileCatalog, start};
use std::sync::Arc;

fn wait(catalog: &MobileCatalog) -> IndexState {
    let now = std::time::Instant::now();
    while catalog.state() == IndexState::Loading {
        assert!(now.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    catalog.state()
}

#[test]
fn catalog_writes_only_in_private_data_and_recovers_after_revocation() {
    let data = scratch("data");
    start(data.to_string_lossy().into_owned());
    let dir = scratch("vault");
    let vault = Arc::new(open(&dir, true));
    let identity = dir.to_string_lossy();
    let catalog = vault.clone().open_catalog(&identity).unwrap();
    assert_eq!(wait(&catalog), IndexState::Empty);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let private = fs::read_dir(data.join("mobile-vaults"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(".datalith");
    assert!(private.join("catalog.db").is_file());
    assert!(private.join("search_index/meta.json").is_file());
    fs::create_dir(dir.join(".datalith")).unwrap();
    let desktop = dir.join(".datalith/catalog.db");
    fs::write(&desktop, "desktop").unwrap();
    fs::write(dir.join("a.bin"), [255]).unwrap();
    let note = dir.join("A.md");
    fs::write(&note, "apple").unwrap();
    drop(catalog);
    let catalog = vault.clone().open_catalog(&identity).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
    assert_eq!(fs::read_dir(dir.join(".datalith")).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(&desktop).unwrap(), "desktop");
    assert_eq!(fs::read_to_string(&note).unwrap(), "apple");
    assert_eq!(fs::read(dir.join("a.bin")).unwrap(), [255]);
    assert!(
        vault
            .entries()
            .unwrap()
            .iter()
            .any(|e| e.path == "a.bin" && !e.readable)
    );
    check_ranked_search(&catalog, &dir);
    let moved = dir.with_extension("moved");
    fs::rename(&dir, &moved).unwrap();
    assert!(catalog.refresh().is_err());
    assert_eq!(catalog.state(), IndexState::Error);
    fs::rename(&moved, &dir).unwrap();
    fs::remove_file(note).unwrap();
    catalog.refresh().unwrap();
    assert_eq!(catalog.state(), IndexState::Empty);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(data).unwrap();
}

fn check_ranked_search(catalog: &MobileCatalog, dir: &Path) {
    let note = dir.join("A.md");
    let other = dir.join("Café.todotxt");
    fs::write(&note, "🎵 déjà Café").unwrap();
    fs::write(&other, "plan").unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.search("apple").unwrap().is_empty());
    let hits = catalog.search("café").unwrap();
    assert_eq!(hits.len(), 2);
    let first = hits.first().unwrap();
    let last = hits.last().unwrap();
    assert!(first.score > last.score && last.score > 0.0);
    assert_eq!(first.item.icon, "todo");
    assert_eq!(last.item.path, "A.md");
    assert_eq!(last.item.title, "A");
    assert_eq!(last.item.icon, "note");
    assert_eq!(last.snippet, "🎵 déjà Café");
    let range = last.highlights.first().unwrap();
    assert_eq!((range.start, range.end), (8, 12));
    fs::remove_file(other).unwrap();
    fs::write(note, "🎵 déjà Théé").unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.search("café").unwrap().is_empty());
    assert_eq!(catalog.search("théé").unwrap().len(), 1);
}
