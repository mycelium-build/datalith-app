#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]

use datalith_mobile::{DocumentInfo, DocumentProvider, MobileVault, TextKey, VaultError};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct ReadProbe {
    listings: std::sync::atomic::AtomicUsize,
    weak: bool,
    dates: bool,
    paths: std::sync::Mutex<Vec<String>>,
    list_hold: std::sync::Mutex<Option<Arc<std::sync::Barrier>>>,
    hold: std::sync::Mutex<Option<Arc<std::sync::Barrier>>>,
    active: std::sync::atomic::AtomicUsize,
    peak: std::sync::atomic::AtomicUsize,
}

#[derive(Default)]
struct Directory {
    probe: Option<Arc<ReadProbe>>,
    root: PathBuf,
    revisions: bool,
    creation: Option<fn(&Path) -> Option<i64>>,
    offline: Option<String>,
    placeholder: Option<String>,
    deferred: Arc<std::sync::atomic::AtomicBool>,
    hang: Option<Arc<std::sync::Barrier>>,

    adjust_rename: bool,
    normalize: Option<fn(String) -> String>,
    alias: Option<(&'static str, &'static str)>,
    reject_hops: std::sync::atomic::AtomicUsize,
    refuse_create: bool,
    cannot_recreate: Option<String>,
    interrupt: std::sync::atomic::AtomicBool,
    lost_reply: std::sync::atomic::AtomicBool,
    lost_delete: std::sync::atomic::AtomicBool,
    reads: Arc<std::sync::atomic::AtomicUsize>,
    delay: Option<Arc<std::sync::Mutex<()>>>,
}

fn unavailable(_: std::io::Error) -> VaultError {
    VaultError::Unavailable
}

impl Directory {
    fn documents(&self, parent: &str, recursive: bool) -> Result<Vec<DocumentInfo>, VaultError> {
        let mut pending = vec![self.root.join(parent)];
        let mut items = Vec::new();
        while let Some(dir) = pending.pop() {
            for item in fs::read_dir(dir).map_err(unavailable)? {
                let item = item.map_err(unavailable)?.path();
                let folder = item.is_dir();
                let weak = self.probe.as_ref().is_some_and(|p| p.weak);
                let metadata =
                    (self.revisions || weak || self.probe.as_ref().is_some_and(|p| p.dates))
                        .then(|| item.metadata().unwrap());
                let modified = metadata
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|d| i64::try_from(d.as_nanos()).ok());
                items.push(DocumentInfo {
                    can_rename_case: !self.adjust_rename,
                    can_recreate: self
                        .cannot_recreate
                        .as_ref()
                        .filter(|name| item.ends_with(name))
                        .map(|_| false),
                    available: !self.deferred.load(std::sync::atomic::Ordering::Relaxed)
                        && !self.placeholder.as_ref().is_some_and(|p| item.ends_with(p)),
                    weak_metadata: weak,
                    size_bytes: metadata.as_ref().map(fs::Metadata::len),
                    modified_ns: modified,
                    created_ns: self.creation.and_then(|date| date(&item)),
                    #[cfg(unix)]
                    revision: metadata.as_ref().filter(|_| self.revisions).map(|m| {
                        use std::os::unix::fs::MetadataExt;
                        format!("{}:{}:{}", m.ino(), m.ctime(), m.ctime_nsec())
                    }),
                    #[cfg(not(unix))]
                    revision: metadata
                        .as_ref()
                        .filter(|_| self.revisions)
                        .map(|m| format!("{:?}", m.created())),
                    path: item
                        .strip_prefix(&self.root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    folder,
                });
                if folder && recursive {
                    pending.push(item);
                }
            }
        }
        // Model a provider with byte-distinct names even on a host volume
        // that cannot store both spellings in the same folder.
        if let Some((physical, listed)) = self.alias {
            for item in &mut items {
                if item.path == physical {
                    item.path = listed.into();
                }
            }
        }
        Ok(items)
    }
}

impl DocumentProvider for Directory {
    fn list(&self) -> Result<Vec<DocumentInfo>, VaultError> {
        self.pause();
        if let Some(probe) = &self.probe {
            probe
                .listings
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(barrier) = self
            .probe
            .as_ref()
            .and_then(|p| p.list_hold.lock().unwrap().take())
        {
            barrier.wait();
            barrier.wait();
        }
        self.documents("", true)
    }

    fn list_children(&self, parent: String) -> Result<Vec<DocumentInfo>, VaultError> {
        self.documents(&parent, false)
    }

    fn read(&self, path: String) -> Result<Vec<u8>, VaultError> {
        self.pause();
        if let Some(probe) = &self.probe {
            use std::sync::atomic::Ordering::Relaxed;
            probe.paths.lock().unwrap().push(path.clone());
            let active = probe.active.fetch_add(1, Relaxed).saturating_add(1);
            probe.peak.fetch_max(active, Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(10));
            probe.active.fetch_sub(1, Relaxed);
        }
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if path == "hang.md"
            && let Some(hang) = &self.hang
        {
            hang.wait();
            hang.wait();
        }
        if self.offline.as_ref() == Some(&path) {
            return Err(VaultError::Unavailable);
        }
        let name = self
            .alias
            .filter(|(_, listed)| *listed == path)
            .map_or(path.as_str(), |(physical, _)| physical);
        let bytes = fs::read(self.root.join(name)).map_err(unavailable)?;
        let hold = self
            .probe
            .as_ref()
            .and_then(|p| p.hold.lock().unwrap().take());
        if let Some(barrier) = hold {
            barrier.wait();
            barrier.wait();
        }
        Ok(bytes)
    }

    fn write(&self, path: String, expected: Vec<u8>, data: Vec<u8>) -> Result<(), VaultError> {
        let _mutation = self.delay.as_ref().map(|delay| delay.try_lock().unwrap());
        if self.read(path.clone())? != expected {
            return Err(VaultError::Conflict);
        }
        fs::write(self.root.join(path), data).map_err(unavailable)
    }

    fn create(&self, path: String, folder: bool, data: Vec<u8>) -> Result<(), VaultError> {
        let _mutation = self.delay.as_ref().map(|delay| delay.try_lock().unwrap());
        if self.refuse_create {
            return Err(VaultError::Unavailable);
        }
        let path = self.root.join(path);
        if data == b"0123456789"
            && self
                .interrupt
                .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            fs::File::create_new(path)
                .and_then(|mut f| f.write_all(b"01234"))
                .map_err(unavailable)?;
            return Err(VaultError::Unavailable);
        }
        if folder {
            fs::create_dir(path)
        } else {
            fs::File::create_new(path).and_then(|mut f| f.write_all(&data))
        }
        .map_err(unavailable)
    }

    fn rename(&self, from: String, to: String) -> Result<(), VaultError> {
        let _mutation = self.delay.as_ref().map(|delay| delay.try_lock().unwrap());
        if from.starts_with("Datalith-rename-")
            && self
                .reject_hops
                .try_update(
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                    |n| n.checked_sub(1),
                )
                .is_ok()
        {
            return Err(VaultError::Unavailable);
        }
        let to = if let Some(normalize) = self.normalize {
            normalize(to)
        } else if self.adjust_rename {
            format!("{to}.adjusted")
        } else {
            to
        };
        if self.root.join(&to).exists() {
            return Err(VaultError::Conflict);
        }
        fs::rename(self.root.join(from), self.root.join(&to)).map_err(unavailable)?;
        if (to == "lost.md" || to == "F/lost.md" || to == "Folder/De\u{301}part.md")
            && self
                .lost_reply
                .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(VaultError::Unavailable);
        }
        Ok(())
    }

    fn delete(&self, path: String, expected: Option<Vec<u8>>) -> Result<(), VaultError> {
        let _mutation = self.delay.as_ref().map(|delay| delay.try_lock().unwrap());
        if let Some(expected) = expected {
            if self.read(path.clone())? != expected {
                return Err(VaultError::Conflict);
            }
        } else if !self.root.join(&path).is_dir() {
            return Err(VaultError::Conflict);
        }
        let path = self.root.join(path);
        if path.is_dir() {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
        .map_err(unavailable)?;
        if self
            .lost_delete
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(VaultError::Unavailable);
        }
        Ok(())
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mobile-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir
}

fn open(dir: &Path, read_only: bool) -> MobileVault {
    MobileVault::new(
        Box::new(Directory {
            root: dir.to_owned(),
            ..Directory::default()
        }),
        read_only,
    )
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

#[test]
fn a_conflicting_draft_is_kept_beside_its_document() {
    let dir = scratch("copy");
    fs::create_dir(dir.join("a")).unwrap();
    fs::write(dir.join("a/Note.md"), "theirs").unwrap();
    let vault = open(&dir, false);
    let first = vault.save_copy("a/Note.md", "mine é").unwrap();
    let second = vault.save_copy("a/Note.md", "again").unwrap();
    assert!(first.starts_with("a/") && first != "a/Note.md" && second != first);
    for (path, text) in [
        ("a/Note.md", "theirs"),
        (&*first, "mine é"),
        (&*second, "again"),
    ] {
        assert_eq!(vault.read_text(path.into()).unwrap(), text);
    }
    assert!(open(&dir, true).save_copy("a/Note.md", "no").is_err());
    fs::remove_file(dir.join("a/Note.md")).unwrap();
    assert_eq!(vault.save_copy("a/Note.md", "kept").unwrap(), "a/Note.md");
    fs::remove_dir_all(dir).unwrap();
}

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
    check_missing_move();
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
    assert!(matches!(
        catalog.delete_item("a.bin"),
        Err(VaultError::ReadOnly)
    ));
    drop(catalog);
    let docs = datalith_mobile::documentation_catalog().unwrap();
    assert_eq!(wait(&docs), IndexState::Ready);
    assert!(
        docs.image_bytes("examples/bases/notes/covers/deep-work.png".into())
            .unwrap()
            .starts_with(b"\x89PNG")
    );
    drop(docs);
    check_weak_metadata();
    check_verification_cursor();
    check_paused_callback();
    check_verification_save();
    check_scan_parallelism();
    check_links();
    check_reader();
    keeps_links_and_structure_in_a_folder_note();
    check_source_ranges();
    check_suggestions();
    check_case_rename();
    check_operations(&dir);
    check_hidden_descendants();
    check_skipped_documents();
    check_provider_names();
    #[cfg(unix)]
    check_existing_names();
    check_dotted_titles();
    check_interrupted_restore();
    check_reopening();
    check_concurrent_reopen(&data);
    check_superseded_move();
    check_dismissed_move();
    check_deleted_backlink();
    check_undo_selection(&data);
    check_stage_cleanup();
    check_retained_copy(&data);
    check_during_scan();
    check_hanging_read();
    check_deferred();
    check_scan_cost();
    check_unfinished_definition();
    check_bases();
    check_cell_spaces();
    check_cards();
    check_folder_board();
    check_incremental_catalog();
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(data).unwrap();
}

fn check_ranked_search(catalog: &MobileCatalog, dir: &Path) {
    let note = dir.join("A.md");
    let other = dir.join("Café.todotxt");
    fs::write(&note, "🎵 déjà Café").unwrap();
    fs::write(&other, "plan").unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.search("apple", None).unwrap().is_empty());
    let hits = catalog.search("café", None).unwrap();
    assert_eq!(hits.len(), 2);
    let first = hits.first().unwrap();
    let last = hits.last().unwrap();
    assert!(first.score > last.score && last.score > 0.0);
    assert_eq!(first.display_score, 100);
    assert!((1..=100).contains(&last.display_score));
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
    assert!(catalog.search("café", None).unwrap().is_empty());
    assert_eq!(catalog.search("théé", None).unwrap().len(), 1);
}

fn check_operations(dir: &Path) {
    check_operation_listings();
    let vault = Arc::new(open(dir, false));
    let folder = vault.create_item("", TextKey::NewFolder, "Work").unwrap();
    let note = vault.create_item(&folder, TextKey::NewNote, "One").unwrap();
    let tasks = vault
        .create_item(&folder, TextKey::NewTasks, "Plan")
        .unwrap();
    let base = vault
        .create_item(&folder, TextKey::NewBase, "Table")
        .unwrap();
    assert_eq!(tasks, "Work/Plan.todotxt");
    assert_eq!(
        vault.read_text(base).unwrap(),
        datalith_vault::file_ops::NEW_BASE_CONTENT
    );
    let links = dir.join("Links.md");
    fs::write(&links, "[[Work/One]] and [[One|label]]").unwrap();
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let renamed = catalog.rename_item(&note, "Two").unwrap();
    assert_eq!(renamed.path, "Work/Two.md");
    assert_eq!(renamed.updated, ["Links.md"]);
    assert_eq!(renamed.failed, Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "[[Work/Two]] and [[Two|label]]"
    );
    let moved = catalog.move_item(&renamed.path, "").unwrap();
    assert_eq!(moved.path, "Two.md");
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "[[Two]] and [[Two|label]]"
    );
    assert!(catalog.move_item(&folder, &folder).is_err());
    fs::write(dir.join("Work/file.bin"), [255, 0, 1]).unwrap();
    let copy = catalog.duplicate(&folder).unwrap();
    assert_eq!(copy, "Work 1");
    assert_eq!(fs::read(dir.join("Work 1/file.bin")).unwrap(), [255, 0, 1]);
    catalog.delete_item(&copy).unwrap();
    assert!(!dir.join(&copy).exists());
    fs::write(dir.join(&copy), "newcomer").unwrap();
    assert!(catalog.undo_delete().is_err());
    assert_eq!(fs::read_to_string(dir.join(&copy)).unwrap(), "newcomer");
    fs::remove_file(dir.join(&copy)).unwrap();
    assert_eq!(catalog.undo_delete().unwrap(), copy);
    assert_eq!(fs::read(dir.join("Work 1/file.bin")).unwrap(), [255, 0, 1]);
    assert!(catalog.delete_item("../other").is_err());
    assert!(catalog.rename_item("Links.md", "../outside").is_err());
}

fn check_hidden_descendants() {
    let dir = scratch("hidden");
    fs::create_dir_all(dir.join("W/Sub")).unwrap();
    fs::write(dir.join("W/Sub/.secret"), "hidden").unwrap();
    fs::write(dir.join("W/z.md"), "visible").unwrap();
    let vault = Arc::new(open(&dir, false));
    assert_eq!(vault.entries().unwrap().len(), 3);
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let error = catalog.delete_item("W").unwrap_err();
    assert!(matches!(error, VaultError::UnlistedChildren));
    assert_eq!(fs::read_to_string(dir.join("W/z.md")).unwrap(), "visible");
    assert_eq!(
        fs::read_to_string(dir.join("W/Sub/.secret")).unwrap(),
        "hidden"
    );
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}
fn check_skipped_documents() {
    let dir = scratch("skip");
    fs::create_dir(dir.join("Work")).unwrap();
    fs::write(dir.join("Work/A.md"), "orchard").unwrap();
    fs::write(dir.join("Links.md"), "[[Work/A]]").unwrap();
    fs::write(dir.join("Work/bad.md"), [255]).unwrap();
    fs::write(dir.join("odd\\path.md"), "ignored").unwrap();
    fs::write(dir.join("offline.md"), "cloud").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            offline: Some("offline.md".into()),
            ..Directory::default()
        }),
        false,
    ));
    let entries = vault.entries().unwrap();
    assert!(entries.iter().any(|e| e.path == "Work/A.md"));
    assert!(!entries.iter().any(|e| e.path.contains('\\')));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(
        catalog.skipped_files(),
        ["Work/bad.md", "odd\\path.md", "offline.md"]
    );
    assert_eq!(catalog.search("orchard", None).unwrap().len(), 1);
    let renamed = catalog.rename_item("Work", "Home").unwrap();
    assert_eq!(renamed.updated, ["Links.md"]);
    assert_eq!(
        renamed.failed,
        ["Home/bad.md", "odd\\path.md", "offline.md"]
    );
    let moved = catalog.move_item("Home/A.md", "").unwrap();
    assert_eq!(moved.failed, renamed.failed);
    assert_eq!(fs::read_to_string(dir.join("Links.md")).unwrap(), "[[A]]");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_provider_names() {
    let dir = scratch("names");
    fs::create_dir(dir.join("W")).unwrap();
    for path in ["A.md", "Café.md", "W/a.md"] {
        fs::write(dir.join(path), "original").unwrap();
    }
    fs::write(dir.join("Links.md"), "[[A]]").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            adjust_rename: true,
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    for name in [
        "a ",
        "  .hidden",
        "a\t",
        "Why?",
        "a*",
        "a:",
        "a<",
        "a>",
        "a|",
        "a\"",
        "a\u{1}",
        "a.",
    ] {
        assert!(vault.create_item("", TextKey::NewNote, name).is_err());
        assert!(catalog.rename_item("A.md", name).is_err());
    }
    for name in ["a", "CAFÉ", "Cafe\u{301}"] {
        assert!(matches!(
            vault.create_item("", TextKey::NewNote, name),
            Err(VaultError::Conflict)
        ));
        assert!(matches!(
            catalog.rename_item("A.md", name),
            Err(VaultError::Conflict)
        ));
    }
    assert!(matches!(
        catalog.move_item("A.md", "W"),
        Err(VaultError::Conflict)
    ));
    assert!(dir.join("A.md").exists());
    assert!(matches!(
        catalog.rename_item("A.md", "B"),
        Err(VaultError::Conflict)
    ));
    assert!(dir.join("B.md.adjusted").exists());
    assert_eq!(fs::read_to_string(dir.join("Links.md")).unwrap(), "[[A]]");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_dotted_titles() {
    let dir = scratch("titles");
    fs::write(dir.join("Notes.md"), "visible").unwrap();
    let catalog = Arc::new(open(&dir, false))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let note = catalog.rename_item("Notes.md", "Meeting 12.05").unwrap();
    assert_eq!(note.path, "Meeting 12.05.md");
    let list = catalog
        .rename_item(&note.path, "Meeting 12.05.TODOTXT")
        .unwrap();
    assert_eq!(list.path, "Meeting 12.05.TODOTXT");
    // A keyboard adds a space after the word it suggests.
    let suggested = catalog.rename_item(&list.path, "Voyage ").unwrap();
    assert_eq!(suggested.path, "Voyage.TODOTXT");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_incremental_catalog() {
    use std::sync::atomic::Ordering;
    let dir = scratch("incremental");
    for i in 0..2000 {
        fs::write(dir.join(format!("Note{i}.md")), format!("orchard {i}")).unwrap();
    }
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            reads: Arc::clone(&reads),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    reads.store(0, Ordering::Relaxed);
    check_base_window(&catalog);
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    let start = std::time::Instant::now();
    vault
        .save("Note0.md".into(), "orchard 0".into(), "apricot")
        .unwrap();
    let save_reads = reads.swap(0, Ordering::Relaxed);
    eprintln!("2000 notes, save {:?}, {save_reads} reads", start.elapsed());
    assert_eq!(catalog.search("apricot", None).unwrap().len(), 1);
    let start = std::time::Instant::now();
    catalog.rename_item("Note0.md", "Tree").unwrap();
    let rename_reads = reads.swap(0, Ordering::Relaxed);
    eprintln!(
        "2000 notes, rename {:?}, {rename_reads} reads",
        start.elapsed()
    );
    assert_eq!(
        catalog
            .search("apricot", None)
            .unwrap()
            .first()
            .unwrap()
            .item
            .path,
        "Tree.md"
    );
    assert!(save_reads <= 3 && rename_reads <= 1);
    let copy = catalog.duplicate("Tree.md").unwrap();
    assert_eq!(catalog.search("apricot", None).unwrap().len(), 2);
    catalog.delete_item(&copy).unwrap();
    assert_eq!(catalog.search("apricot", None).unwrap().len(), 1);
    catalog.undo_delete().unwrap();
    assert_eq!(catalog.search("apricot", None).unwrap().len(), 2);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

impl Directory {
    fn pause(&self) {
        if self.delay.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
}

fn check_during_scan() {
    use std::sync::atomic::Ordering;
    let dir = scratch("slow");
    for i in 0..50 {
        fs::write(dir.join(format!("{i}.md")), "old").unwrap();
    }
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            reads: Arc::clone(&reads),
            delay: Some(Arc::default()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    std::thread::scope(|s| {
        let deleted = s.spawn(|| catalog.delete_item("1.md"));
        let renamed = s.spawn(|| catalog.rename_item("2.md", "moved"));
        let searched = s.spawn(|| catalog.search("old", None));
        let saved = s.spawn(|| {
            let start = std::time::Instant::now();
            while reads.load(Ordering::Relaxed) < 2 {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert_eq!(catalog.scan_tree().unwrap().len(), 50);
            vault
                .save("0.md".into(), "old".into(), "watermelon")
                .unwrap();
            assert!(reads.load(Ordering::Relaxed) < 25);
            assert_eq!(fs::read_to_string(dir.join("0.md")).unwrap(), "watermelon");
            vault.save_copy("0.md", "banana").unwrap();
            vault.create_item("", TextKey::NewNote, "Mango").unwrap();
        });
        saved.join().unwrap();
        assert!(matches!(deleted.join().unwrap(), Err(VaultError::Indexing)));
        assert!(matches!(renamed.join().unwrap(), Err(VaultError::Indexing)));
        assert!(searched.join().unwrap().is_err());
    });
    assert!(dir.join("1.md").exists() && dir.join("2.md").exists());
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(catalog.search("watermelon", None).unwrap().len(), 1);
    reads.store(0, Ordering::Relaxed);
    std::thread::scope(|s| {
        let refresh = s.spawn(|| catalog.refresh());
        let start = std::time::Instant::now();
        while reads.load(Ordering::Relaxed) < 3 {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        vault
            .save("0.md".into(), "watermelon".into(), "pineapple")
            .unwrap();
        assert!(reads.load(Ordering::Relaxed) < 25);
        refresh.join().unwrap().unwrap();
    });
    assert!(catalog.search("watermelon", None).unwrap().is_empty());
    for term in ["pineapple", "banana", "mango"] {
        assert_eq!(catalog.search(term, None).unwrap().len(), 1);
    }
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_interrupted_restore() {
    let dir = scratch("retry");
    fs::create_dir(dir.join("W")).unwrap();
    fs::write(dir.join("W/a.md"), "first").unwrap();
    fs::write(dir.join("W/b.md"), "0123456789").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            interrupt: true.into(),
            lost_reply: true.into(),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    catalog.delete_item("W").unwrap();
    assert_eq!(catalog.state(), IndexState::Empty);
    assert!(catalog.undo_delete().is_err());
    assert_eq!(fs::read_to_string(dir.join("W/a.md")).unwrap(), "first");
    assert_eq!(catalog.search("first", None).unwrap().len(), 1);
    assert_eq!(catalog.undo_delete().unwrap(), "W");
    assert_eq!(
        fs::read_to_string(dir.join("W/b.md")).unwrap(),
        "0123456789"
    );
    assert_eq!(fs::read_dir(dir.join("W")).unwrap().count(), 2);
    fs::write(dir.join("lost.md"), "received").unwrap();
    catalog.delete_item("lost.md").unwrap();
    assert!(catalog.undo_delete().is_err());
    assert_eq!(catalog.undo_delete().unwrap(), "lost.md");
    assert_eq!(fs::read_to_string(dir.join("lost.md")).unwrap(), "received");
    catalog.delete_item("W/b.md").unwrap();
    fs::write(dir.join("W/b.md"), "01234").unwrap();
    assert!(catalog.undo_delete().is_err());
    assert_eq!(fs::read_to_string(dir.join("W/b.md")).unwrap(), "01234");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_scan_cost() {
    use std::sync::atomic::Ordering;
    let dir = scratch("scan-cost");
    for i in 0..2000 {
        fs::write(dir.join(format!("Note{i}.md")), format!("orchard {i}")).unwrap();
    }
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            revisions: true,
            reads: Arc::clone(&reads),
            ..Directory::default()
        }),
        false,
    ));
    let measure = |label: &str| {
        let start = std::time::Instant::now();
        let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            if label == "cold" { 2000 } else { 0 }
        );
        eprintln!(
            "scan {label} {:?} {} reads",
            start.elapsed(),
            reads.swap(0, Ordering::Relaxed)
        );
        catalog
    };
    drop(measure("cold"));
    let catalog = measure("warm");
    for count in [0, 1, 100] {
        for i in 0..count {
            fs::write(
                dir.join(format!("Note{i}.md")),
                format!("harvest {count} {i}"),
            )
            .unwrap();
        }
        let start = std::time::Instant::now();
        catalog.refresh().unwrap();
        assert_eq!(reads.load(Ordering::Relaxed), count);
        eprintln!(
            "scan {count} {:?} {} reads",
            start.elapsed(),
            reads.swap(0, Ordering::Relaxed)
        );
        assert_eq!(
            catalog.search("harvest", None).unwrap().is_empty(),
            count == 0
        );
    }
    let path = dir.join("Note101.md");
    let time = path.metadata().unwrap().modified().unwrap();
    fs::write(&path, "peaches 101").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time)
        .unwrap();
    #[cfg(unix)]
    {
        catalog.refresh().unwrap();
        assert_eq!(catalog.search("peaches", None).unwrap().len(), 1);
    }
    fs::remove_file(path).unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.search("peaches", None).unwrap().is_empty());
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn keeps_links_and_structure_in_a_folder_note() {
    use datalith_mobile::{BlockContent as B, Destination as D};
    let dir = scratch("folder-note");
    fs::write(dir.join("Garden.md"), "Plants").unwrap();
    fs::write(dir.join("plant.png"), [0, 255, 42]).unwrap();
    let catalog = Arc::new(open(&dir, true))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let source = "---\ntags: [sun, soil]\n---\n> - [x] [[Garden]]\n\n| Photo | Next |\n|---|---|\n| ![Plant](plant.png) | [[Winter]] |";
    let note = catalog.reader("May.md", source);
    assert_eq!(note.properties.first().map(|p| p.values.len()), Some(2));
    assert!(matches!(
        note.blocks.first().map(|b| &b.content),
        Some(B::Quote { .. })
    ));
    assert!(
        note.blocks.iter().any(
            |b| matches!(&b.content, B::Item { checkbox: Some(c) } if c.checked && b.depth == 2)
        )
    );
    assert!(note.blocks.iter().any(|b| matches!(&b.content, B::Paragraph { spans }
        if matches!(spans.first().and_then(|s| s.link.as_ref()), Some(D::Local { path }) if path == "Garden.md"))));
    let row = note
        .blocks
        .last()
        .and_then(|b| match &b.content {
            B::Table { rows, .. } => rows.first(),
            _ => None,
        })
        .unwrap();
    assert!(
        matches!(row.first().and_then(|cell| cell.first()?.media.as_ref()), Some(D::Local { path }) if path == "plant.png")
    );
    assert!(matches!(
        row.last().and_then(|cell| cell.first()?.link.as_ref()),
        Some(D::Missing { .. })
    ));
    fs::remove_dir_all(dir).unwrap();
}

fn check_footnotes(catalog: &MobileCatalog) {
    use datalith_mobile::{BlockContent, Destination, toggle_checkbox};
    let source = "---\r\ntitle: 🌲\r\n---\r\n[^b]: [[Page One|é]]\r\n\r\n    - [ ] in note\r\n\r\n- [x] 😀 See[^b] and again[^b]\r\n";
    let model = catalog.reader("notes/from.md", source);
    let at =
        |s: &str| u32::try_from(source.split_once(s).unwrap().0.encode_utf16().count()).unwrap();
    let mut anchors = Vec::new();
    let mut boxes = Vec::new();
    let mut links = Vec::new();
    for block in model.blocks {
        let spans = match block.content {
            BlockContent::Item { checkbox: Some(c) } => {
                boxes.push(c.offset);
                continue;
            }
            BlockContent::Paragraph { spans } => spans,
            _ => continue,
        };
        for span in spans {
            if let Some(marker) = span.footnote {
                anchors.push((
                    marker.number,
                    marker.definition,
                    span.source_start,
                    span.source_end,
                    span.value,
                ));
            } else if span.wiki
                && matches!(span.link, Some(Destination::Local { path }) if path == "Page One.md")
            {
                links.push((span.source_start, span.value));
            }
        }
    }
    assert_eq!(
        anchors,
        [
            (1, false, at("[^b] and"), at(" and"), "¹".into()),
            (
                1,
                false,
                at("[^b]\r"),
                at("[^b]\r").saturating_add(4),
                "¹".into()
            ),
            (1, true, at("[^b]:"), at(" [[Page"), "1. ".into())
        ]
    );
    assert_eq!(links, [(at("é]]"), "é".into())]);
    assert_eq!(boxes, [at("[x]"), at("[ ]")]);
    assert_eq!(
        toggle_checkbox(source.into(), at("[ ]")).unwrap(),
        source.replace("[ ]", "[x]")
    );
}

fn check_linked_heading(catalog: &MobileCatalog) {
    use datalith_mobile::{BlockContent, Destination};
    let linked = catalog.reader("notes/from.md", "[[Page One#The garden|Go]]");
    let span = linked
        .blocks
        .first()
        .and_then(|block| match &block.content {
            BlockContent::Paragraph { spans } => spans.first(),
            _ => None,
        })
        .unwrap();
    assert_eq!(span.target.as_deref(), Some("Page%20One#The%20garden"));
    assert!(matches!(&span.link, Some(Destination::Local { path }) if path == "Page One.md"));
}

fn check_reader() {
    use datalith_mobile::{BlockContent as B, Destination as D, NoteValue as V, toggle_checkbox};
    let dir = scratch("reader");
    fs::create_dir(dir.join("notes")).unwrap();
    fs::write(dir.join("Page One.md"), "body").unwrap();
    fs::write(dir.join("notes/pic.png"), [0, 255, 42]).unwrap();
    let catalog = Arc::new(open(&dir, true))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let source = "---\r\nflags: [true, 23, '23', '[[Page One|see]]']\r\n---\r\n# 🌲 [[Page One|x]]\r\n\r\n> > deep\r\n> shallow\r\n\r\n> [!NOTE] Tip\r\n\r\n1. [ ] **first**\r\n   - [X] child\r\n\r\n---\r\n\r\n| abc | z |\r\n| --- | --- |\r\n| *a* | `b` |\r\n\r\n![alt](pic.png) ![[Page One]] ![no](missing.png) [ext](https://example.com) [[gone]]\r\n\r\n```rust\r\n- [ ] literal\r\n```";
    ranges::check(&catalog);
    check_outline(&catalog);
    check_linked_heading(&catalog);
    check_footnotes(&catalog);
    let doc = catalog.reader("notes/from.md", source);
    let prop = doc.properties.first().unwrap();
    assert!(
        prop.list
            && matches!(prop.values.as_slice(),[V::Flag{value:true},V::Numeric{..},V::Text{..},V::Link{label,destination:D::Local{path}}] if label=="see" && path=="Page One.md")
    );
    let mut checks = Vec::new();
    let mut spans = Vec::new();
    for block in &doc.blocks {
        match &block.content {
            B::Item { checkbox: Some(c) } => checks.push((c.offset, c.checked, block.depth)),
            B::Paragraph { spans: s } | B::Heading { spans: s, .. } => spans.extend(s),
            _ => {}
        }
    }
    let pos = |text: &str| {
        u32::try_from(source.split_once(text).unwrap().0.encode_utf16().count()).unwrap()
    };
    assert_eq!(
        checks,
        [(pos("[ ] **"), false, 1), (pos("[X]"), true, 3)],
        "{doc:#?}"
    );
    assert_eq!(
        toggle_checkbox(source.into(), pos("[X]")).unwrap(),
        source.replace("[X]", "[ ]")
    );
    assert!(toggle_checkbox(source.into(), pos("[ ] literal")).is_none());
    assert!(
        doc.blocks
            .iter()
            .any(|b| matches!(&b.content,B::Quote{callout:Some(s)} if s=="NOTE"))
    );
    assert!(
        doc.blocks.iter().any(
            |b| matches!(&b.content,B::Table{headers,rows} if headers.len()==2 && rows.len()==1)
        )
    );
    assert!(
        doc.blocks
            .iter()
            .any(|b| matches!(&b.content,B::Code{language:Some(l),..} if l=="rust"))
    );
    assert!(doc.blocks.iter().any(|b| matches!(&b.content, B::Rule)));
    assert!(spans.iter().any(|s| s.styles.contains(&datalith_mobile::InlineStyle::Strong) && s.value == "first"));
    assert!(
        spans
            .iter()
            .any(|s| s.wiki && s.value == "x" && matches!(&s.link, Some(D::Local { .. })))
    );
    assert!(
        spans
            .iter()
            .any(|s| s.embed && matches!(&s.media,Some(D::Local{path}) if path=="Page One.md"))
    );
    assert!(
        spans
            .iter()
            .any(|s| matches!(&s.media, Some(D::Missing { .. })))
    );
    assert!(
        spans
            .iter()
            .any(|s| matches!(&s.media,Some(D::Local{path}) if path=="notes/pic.png"))
    );
    assert!(
        spans
            .iter()
            .any(|s| matches!(&s.link, Some(D::External { .. })))
    );
    assert!(
        spans
            .iter()
            .any(|s| matches!(&s.link, Some(D::Missing { .. })))
    );
    assert_eq!(
        catalog.image_bytes("notes/pic.png".into()).unwrap(),
        [0, 255, 42]
    );
    assert!(catalog.image_bytes("../pic.png".into()).is_err());
    let broken = catalog.reader("a.md", "---\nkey: [\n---\nbody");
    assert!(broken.property_error.is_some() && !broken.blocks.is_empty());
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
fn check_existing_names() {
    let dir = scratch("existing-names");
    fs::create_dir(dir.join("Folder")).unwrap();
    let path = "Folder/Pourquoi ?:*\"<>|.md";
    fs::write(dir.join(path), "original").unwrap();
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    catalog.delete_item("Folder").unwrap();
    assert_eq!(catalog.undo_delete().unwrap(), "Folder");
    assert_eq!(vault.read_text(path.into()).unwrap(), "original");
    let copy = vault.save_copy(path, "draft").unwrap();
    assert_eq!(vault.read_text(copy).unwrap(), "draft");
    let duplicate = catalog.duplicate(path).unwrap();
    assert_eq!(vault.read_text(duplicate).unwrap(), "original");
    let moved = catalog.move_item(path, "").unwrap();
    assert_eq!(vault.read_text(moved.path).unwrap(), "original");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn copies_fall_back_to_the_nearest_folder_and_skip_case_collisions() {
    let dir = scratch("missing-parent");
    fs::create_dir(dir.join("Here")).unwrap();
    fs::write(dir.join("Here/Note.md"), "existing").unwrap();
    fs::write(dir.join("Here/note 1.md"), "another").unwrap();
    let vault = open(&dir, false);
    let path = vault
        .save_copy("Here/Gone/Also gone/Note.md", "draft")
        .unwrap();
    assert_eq!(path, "Here/Note 2.md");
    assert_eq!(vault.read_text(path).unwrap(), "draft");
    assert_eq!(vault.read_text("Here/note 1.md".into()).unwrap(), "another");
    assert_eq!(vault.save_copy("Gone/Note.md", "root").unwrap(), "Note.md");
    assert_eq!(vault.read_text("Note.md".into()).unwrap(), "root");
    fs::remove_dir_all(dir).unwrap();
}

fn check_hanging_read() {
    let dir = scratch("hang");
    fs::write(dir.join("hang-free.md"), "before").unwrap();
    fs::write(dir.join("hang.md"), "slow").unwrap();
    fs::write(dir.join("ready.md"), "before").unwrap();
    let hang = Arc::new(std::sync::Barrier::new(2));
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            hang: Some(hang.clone()),
            delay: Some(Arc::default()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    hang.wait();
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert_eq!(vault.read_text("ready.md".into()).unwrap(), "before");
            send.send(()).unwrap();
        });
        scope.spawn(|| {
            vault.save_copy("ready.md", "mine").unwrap();
            send.send(()).unwrap();
        });
        scope.spawn(|| {
            vault.create_item("", TextKey::NewNote, "created").unwrap();
            send.send(()).unwrap();
        });
        scope.spawn(|| {
            vault
                .save("hang-free.md".into(), "before".into(), "after")
                .unwrap();
            send.send(()).unwrap();
        });
        let completed =
            (0..4).all(|_| recv.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
        assert_eq!(wait(&catalog), IndexState::Ready);
        assert_eq!(catalog.skipped_files(), ["hang.md"]);
        assert_eq!(catalog.search("before", None).unwrap().len(), 1);
        catalog.refresh().unwrap();
        assert_eq!(catalog.skipped_files(), ["hang.md"]);
        assert_eq!(catalog.search("after", None).unwrap().len(), 1);
        hang.wait();
        assert!(completed, "scan read blocked another callback");
    });
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(catalog.search("after", None).unwrap().len(), 1);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_deferred() {
    use std::sync::atomic::Ordering;
    let dir = scratch("deferred");
    fs::write(dir.join("Cloud.md"), "plum").unwrap();
    let provider = Directory {
        root: dir.clone(),
        revisions: true,
        ..Directory::default()
    };
    let deferred = provider.deferred.clone();
    let reads = provider.reads.clone();
    let catalog = Arc::new(MobileVault::new(Box::new(provider), false))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(catalog.search("plum", None).unwrap().len(), 1);
    let listed = || {
        let provider = Directory {
            root: dir.clone(),
            revisions: true,
            ..Directory::default()
        };
        provider.list().unwrap().remove(0)
    };
    assert!(catalog.is_unchanged(&listed()));
    let changes: [fn(&mut DocumentInfo); 6] = [
        |d| d.size_bytes = Some(5),
        |d| d.modified_ns = d.modified_ns.map(|t| t.saturating_add(1)),
        |d| d.revision = Some("other".into()),
        |d| d.revision = None,
        |d| d.available = false,
        |d| d.path = "Unknown.md".into(),
    ];
    for change in changes {
        let mut document = listed();
        change(&mut document);
        assert!(!catalog.is_unchanged(&document), "{}", document.path);
    }
    deferred.store(true, Ordering::Relaxed);
    reads.store(0, Ordering::Relaxed);
    catalog.refresh().unwrap();
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    assert_eq!(catalog.skipped_files(), ["Cloud.md"]);
    assert_eq!(catalog.scan_tree().unwrap().len(), 1);
    assert!(catalog.search("plum", None).unwrap().is_empty());
    assert!(!catalog.is_unchanged(&listed()));
    deferred.store(false, Ordering::Relaxed);
    catalog.refresh().unwrap();
    assert!(catalog.is_unchanged(&listed()));
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    assert_eq!(catalog.skipped_files(), Vec::<String>::new());
    assert_eq!(catalog.search("plum", None).unwrap().len(), 1);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_reopening() {
    let dir = scratch("reopening");
    let reopen = |provider: Directory| {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                ..provider
            }),
            false,
        ))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    fs::create_dir(dir.join("F")).unwrap();
    fs::write(dir.join("F/a.md"), "first").unwrap();
    fs::write(dir.join("F/b.md"), "0123456789").unwrap();
    fs::write(dir.join("Old.md"), "original").unwrap();
    fs::write(dir.join("Links.md"), "[[Old|title]]").unwrap();
    let catalog = reopen(Directory {
        lost_delete: true.into(),
        ..Directory::default()
    });
    catalog.delete_item("F").unwrap_err();
    assert!(!dir.join("F/b.md").exists());
    drop(catalog);
    let catalog = reopen(Directory {
        interrupt: true.into(),
        ..Directory::default()
    });
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    let catalog = reopen(Directory::default());
    assert_eq!(catalog.undo_paths().unwrap(), ["F"]);
    assert_eq!(catalog.undo_delete().unwrap(), "F");
    assert_eq!(
        fs::read_to_string(dir.join("F/b.md")).unwrap(),
        "0123456789"
    );
    catalog.delete_item("F").unwrap();
    drop(catalog);
    let catalog = reopen(Directory {
        interrupt: true.into(),
        ..Directory::default()
    });
    assert!(catalog.undo_delete().is_err());
    assert_eq!(fs::read_to_string(dir.join("F/a.md")).unwrap(), "first");
    drop(catalog);
    let catalog = reopen(Directory {
        lost_reply: true.into(),
        ..Directory::default()
    });
    assert_eq!(catalog.undo_delete().unwrap(), "F");
    assert_eq!(
        fs::read_to_string(dir.join("F/b.md")).unwrap(),
        "0123456789"
    );
    assert!(catalog.rename_item("Old.md", "lost").is_err());
    drop(catalog);
    let catalog = reopen(Directory::default());
    assert_eq!(
        fs::read_to_string(dir.join("Links.md")).unwrap(),
        "[[lost|title]]"
    );
    assert_eq!(fs::read_to_string(dir.join("lost.md")).unwrap(), "original");
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    drop(catalog);
    let catalog = reopen(Directory {
        lost_reply: true.into(),
        ..Directory::default()
    });
    assert!(catalog.move_item("lost.md", "F").is_err());
    drop(catalog);
    fs::write(dir.join("Links.md"), "changed [[Other]]").unwrap();
    let catalog = reopen(Directory::default());
    assert_eq!(
        fs::read_to_string(dir.join("Links.md")).unwrap(),
        "changed [[Other]]"
    );
    assert_eq!(
        catalog.pending_relocation().unwrap(),
        ["lost.md", "F/lost.md", "Links.md"]
    );
    fs::write(dir.join("Links.md"), "[[lost|title]]").unwrap();
    catalog.refresh().unwrap();
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(dir.join("F/lost.md")).unwrap(),
        "original"
    );
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_retained_copy(data: &Path) {
    let dir = scratch("retained");
    fs::write(dir.join("Impossible.md"), "private backup").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            refuse_create: true,
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    catalog.delete_item("Impossible.md").unwrap();
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    let backup = fs::read_dir(data.join("mobile-recovery"))
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|d| fs::read_dir(d.path()).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|d| d.path())
        .find(|dir| dir.join("Impossible.md").is_file())
        .unwrap();
    assert_eq!(
        fs::read_to_string(backup.join("Impossible.md")).unwrap(),
        "private backup"
    );
    fs::create_dir(dir.join("F")).unwrap();
    fs::write(dir.join("F/a.md"), "keep").unwrap();
    fs::write(dir.join("F/z.md"), "keep too").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            cannot_recreate: Some("a.md".into()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert!(matches!(
        catalog.delete_item("F"),
        Err(VaultError::CannotRestore)
    ));
    assert_eq!(fs::read_dir(dir.join("F")).unwrap().count(), 2);
    let copies = catalog.recovery_copies().unwrap();
    assert_eq!(copies.len(), 1);
    let copy = copies.first().unwrap();
    assert_eq!(copy.original_path, "Impossible.md");
    assert_eq!(
        fs::read_to_string(&copy.backup_path).unwrap(),
        "private backup"
    );
    assert_eq!(catalog.undo_delete().unwrap(), "Impossible.md");
    assert_eq!(
        fs::read_to_string(dir.join("Impossible.md")).unwrap(),
        "private backup"
    );
    assert_eq!(catalog.recovery_copies().unwrap().len(), 0);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_stage_cleanup() {
    let dir = scratch("stage-cleanup");
    let file = dir.join("Note.md");
    let stage = |catalog: &MobileCatalog| {
        let copy = catalog.recovery_copies().unwrap().pop().unwrap();
        let id = Path::new(&copy.backup_path)
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        dir.join(format!("Datalith-restore-{id}-1"))
    };
    let reopen = |provider: Directory| {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                ..provider
            }),
            false,
        ))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
        assert_ne!(wait(&catalog), IndexState::Error);
        catalog
    };
    for (bytes, restart, keep) in [
        ("01234", false, false),
        ("0123456789", true, false),
        ("0123", true, false),
        ("foreign", true, true),
    ] {
        fs::write(&file, "0123456789").unwrap();
        let mut catalog = reopen(Directory {
            interrupt: true.into(),
            ..Directory::default()
        });
        catalog.delete_item("Note.md").unwrap();
        assert!(catalog.undo_delete().is_err());
        let temporary = stage(&catalog);
        // Recreate the provider state after a kill before the publishing rename.
        fs::write(&temporary, bytes).unwrap();
        if restart {
            drop(catalog);
            catalog = reopen(Directory::default());
            assert_eq!(temporary.exists(), keep);
        }
        assert_eq!(catalog.undo_delete().unwrap(), "Note.md");
        assert_eq!(fs::read_to_string(&file).unwrap(), "0123456789");
        assert_eq!(temporary.exists(), keep);
        if keep {
            assert_eq!(fs::read_to_string(&temporary).unwrap(), bytes);
        }
    }
    for occupied in [false, true] {
        let folder = dir.join("Folder");
        fs::create_dir(&folder).unwrap();
        let catalog = reopen(Directory {
            refuse_create: true,
            ..Directory::default()
        });
        catalog.delete_item("Folder").unwrap();
        assert!(catalog.undo_delete().is_err());
        let temporary = stage(&catalog);
        fs::create_dir(&temporary).unwrap();
        if occupied {
            fs::write(temporary.join("other"), "foreign").unwrap();
        }
        drop(catalog);
        let catalog = reopen(Directory::default());
        assert_eq!(temporary.exists(), occupied);
        assert_eq!(catalog.undo_delete().unwrap(), "Folder");
        fs::remove_dir(folder).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

fn check_suggestions() {
    let dir = scratch("suggestions");
    fs::create_dir(dir.join("F")).unwrap();
    for file in ["Coffee.md", "Cafe.md", "F/Cafe.md", "Cafe source.md"] {
        fs::write(dir.join(file), "text").unwrap();
    }
    let catalog = Arc::new(open(&dir, false))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let source = "😀 [[Caf]] tail";
    let current = "Cafe source.md";
    assert!(catalog.link_suggestions(current, source, 7).is_empty());
    let choices = catalog.link_suggestions(current, source, 8);
    assert_eq!(choices.len(), 2);
    assert!(
        choices
            .iter()
            .all(|c| c.label == "Cafe" && c.path != current)
    );
    assert!(
        catalog
            .accept_link(current, source.into(), 8, "Coffee.md")
            .is_none()
    );
    let change = catalog
        .accept_link(current, source.into(), 8, "F/Cafe.md")
        .unwrap();
    assert_eq!(change.source, "😀 [[F/Cafe]] tail");
    assert_eq!((change.start, change.end), (13, 13));
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_case_rename() {
    assert_eq!(
        datalith_mobile::text(TextKey::Conflict),
        "This file changed somewhere else. What do you want to keep?"
    );
    let dir = scratch("case");
    let reopen = |reject_hops: usize| {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                reject_hops: reject_hops.into(),
                lost_reply: true.into(),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    fs::write(dir.join("Lost.md"), "data\r\n").unwrap();
    let links = dir.join("Links.md");
    fs::write(&links, "[[Lost]]\r\n").unwrap();
    let catalog = reopen(1);
    assert!(catalog.rename_item("Lost.md", "lost").is_err());
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    assert_eq!(fs::read_to_string(&links).unwrap(), "[[Lost]]\r\n");
    assert_eq!(fs::read_to_string(dir.join("Lost.md")).unwrap(), "data\r\n");
    drop(catalog);

    let catalog = reopen(2);
    assert!(catalog.rename_item("Lost.md", "lost").is_err());
    let pending = catalog.pending_relocation().unwrap();
    let stage = pending.get(2).unwrap();
    assert!(stage.starts_with("Datalith-rename-"));
    assert_eq!(fs::read_to_string(dir.join(stage)).unwrap(), "data\r\n");
    drop(catalog);

    fs::write(dir.join("lost.md"), "foreign").unwrap();
    let catalog = reopen(0);
    assert_eq!(catalog.pending_relocation().unwrap(), pending);
    assert_eq!(fs::read_to_string(dir.join(stage)).unwrap(), "data\r\n");
    assert_eq!(fs::read_to_string(dir.join("lost.md")).unwrap(), "foreign");
    assert_eq!(fs::read_to_string(&links).unwrap(), "[[Lost]]\r\n");
    drop(catalog);
    fs::remove_file(dir.join("lost.md")).unwrap();

    let catalog = reopen(0);
    assert!(!dir.join(stage).exists());
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    let result = catalog.rename_item("Lost.md", "lost").unwrap();
    assert_eq!(result.path, "lost.md");
    assert_eq!(fs::read_to_string(dir.join("lost.md")).unwrap(), "data\r\n");
    assert_eq!(fs::read_to_string(&links).unwrap(), "[[lost]]\r\n");
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    drop(catalog);

    fs::create_dir(dir.join("Folder")).unwrap();
    fs::write(dir.join("Folder/Note.md"), "untouched").unwrap();
    fs::write(&links, "[[Folder/Note]]").unwrap();
    let catalog = reopen(0);
    assert_eq!(
        catalog.rename_item("Folder", "folder").unwrap().path,
        "folder"
    );
    assert_eq!(
        fs::read_to_string(dir.join("folder/Note.md")).unwrap(),
        "untouched"
    );
    assert_eq!(fs::read_to_string(&links).unwrap(), "[[folder/Note]]");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

// start() installs a process-wide data directory. Relaunch the same test binary
// so no in-memory state, open file or old environment survives the move.
#[test]
fn private_container_moves() {
    if let Some(data) = std::env::var_os("DATALITH_TEST_CONTAINER") {
        let data = PathBuf::from(data);
        let before = data.ends_with("before");
        let base = data.parent().unwrap();
        start(data.to_string_lossy().into_owned());
        if !data.ends_with("upgrade") {
            check_moved_scores(base, before);
            check_private_exports(base, &data, before);
            check_moved_documentation();
            check_moved_journals(base, &data, before, false);
            check_moved_journals(base, &data, before, true);
        }
        for revisions in [false, true] {
            check_moved_index(&data, before, revisions);
        }
        return;
    }
    let base = scratch("container");
    let launch = |name| {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "private_container_moves", "--nocapture"])
            .env("DATALITH_TEST_CONTAINER", base.join(name))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };
    launch("before");
    // Previous releases wrote [stamp, versions] and absolute search keys.
    // Even a perfectly matching stamp must not bypass migration.
    for id in ["plain", "trusted"] {
        let path = provider_cache(&base.join("before"), id).join("versions.json");
        let (_, stamp, versions): (u8, u64, serde_json::Value) =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&(stamp, versions)).unwrap()).unwrap();
    }
    fs::rename(base.join("before"), base.join("upgrade")).unwrap();
    launch("upgrade");
    fs::rename(base.join("upgrade"), base.join("after")).unwrap();
    launch("after");
    fs::remove_dir_all(base).unwrap();
}

fn check_moved_documentation() {
    let docs = datalith_mobile::documentation_catalog().unwrap();
    assert_eq!(wait(&docs), IndexState::Ready);
    let hits = docs.search("Welcome", None).unwrap();
    assert!(hits.iter().any(|hit| hit.item.path == "Welcome.md"));
    assert_eq!(hits.first().unwrap().display_score, 100);
    check_local_link(&docs, "Welcome.md", "Basics", "Basics.md");
}

fn check_local_link(catalog: &MobileCatalog, current: &str, name: &str, expected: &str) {
    use datalith_mobile::{BlockContent, Destination};
    let model = catalog.reader(current, &format!("[[{name}]]"));
    let link = match &model.blocks.first().unwrap().content {
        BlockContent::Paragraph { spans } => spans.first().and_then(|span| span.link.as_ref()),
        _ => None,
    };
    assert!(matches!(link, Some(Destination::Local{path}) if path==expected));
    let query = format!("[[{name}");
    let cursor = u32::try_from(query.encode_utf16().count()).unwrap();
    assert!(
        catalog
            .link_suggestions(current, &query, cursor)
            .iter()
            .any(|c| c.path == expected && c.label == name)
    );
}

fn provider_cache(data: &Path, id: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let mut key = String::new();
    for byte in Sha256::digest(id) {
        write!(key, "{byte:02x}").unwrap();
    }
    data.join("mobile-vaults").join(key)
}

fn check_moved_index(data: &Path, before: bool, revisions: bool) {
    let base = data.parent().unwrap();
    let id = if revisions { "trusted" } else { "plain" };
    let root = base.join(id);
    if before {
        fs::create_dir_all(root.join("Notes")).unwrap();
        fs::write(root.join("Notes/Cedar.md"), "orchard").unwrap();
        fs::write(root.join("Links.md"), "[[Cedar]]").unwrap();
        fs::write(root.join("Cloud.md"), "orchard").unwrap();
    }
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: root.clone(),
            revisions,
            reads: Arc::clone(&reads),
            placeholder: Some("Cloud.md".into()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(id).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(
        reads.load(std::sync::atomic::Ordering::Relaxed),
        if before || !revisions || data.ends_with("upgrade") {
            2
        } else {
            0
        }
    );
    assert_eq!(catalog.skipped_files(), ["Cloud.md"]);
    check_local_link(&catalog, "Links.md", "Cedar", "Notes/Cedar.md");
    let hits = catalog.search("orchard", None).unwrap();
    // Inspect the actual index without rescanning. A duplicate under the old
    // absolute path can be invisible to the mobile result filter.
    let cache = provider_cache(data, id);
    let raw = datalith_vault::VaultCatalog::prepare_provider(
        cache.clone(),
        datalith_core::file_types::registered_file_types(),
    )
    .unwrap();
    let indexed = raw.search("orchard");
    assert_eq!(indexed.len(), 1);
    assert_eq!(indexed.first().unwrap().path, cache.join("Notes/Cedar.md"));
    assert_eq!(hits.len(), 1);
    let first = hits.first().unwrap();
    assert_eq!(
        (&*first.item.path, &*first.item.title, first.display_score),
        ("Notes/Cedar.md", "Cedar", 100)
    );
    if data.ends_with("after") {
        vault
            .save("Notes/Cedar.md".into(), "orchard".into(), "grove")
            .unwrap();
        assert!(catalog.search("orchard", None).unwrap().is_empty());
        assert_eq!(catalog.search("grove", None).unwrap().len(), 1);
        fs::remove_file(root.join("Notes/Cedar.md")).unwrap();
        catalog.refresh().unwrap();
        assert!(catalog.search("grove", None).unwrap().is_empty());
        assert_eq!(raw.search("orchard").len(), 0);
        assert_eq!(raw.search("grove").len(), 0);
    }
}

fn check_moved_journals(base: &Path, data: &Path, before: bool, revisions: bool) {
    let id = if revisions {
        "interrupted-trusted"
    } else {
        "interrupted"
    };
    let root = base.join(id);
    if before {
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Keep.md"), "bytes\r\n").unwrap();
        fs::write(root.join("Old.md"), "original").unwrap();
        fs::write(root.join("Links.md"), "[[Old]]").unwrap();
    }
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: root.clone(),
            revisions,
            refuse_create: before,
            lost_reply: before.into(),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.open_catalog(id).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    if before {
        catalog.delete_item("Keep.md").unwrap();
        assert!(catalog.undo_delete().is_err());
        assert!(catalog.rename_item("Old.md", "lost").is_err());
        fs::write(root.join("Links.md"), "[[Other]]").unwrap();
    }
    assert_eq!(
        catalog.pending_relocation().unwrap(),
        ["Old.md", "lost.md", "Links.md"]
    );
    assert_eq!(catalog.undo_paths().unwrap(), ["Keep.md"]);
    let copies = catalog.recovery_copies().unwrap();
    assert_eq!(copies.len(), 1);
    let copy = copies.first().unwrap();
    assert_eq!(copy.original_path, "Keep.md");
    assert!(Path::new(&copy.backup_path).starts_with(data));
    assert_eq!(fs::read(&copy.backup_path).unwrap(), b"bytes\r\n");
    if !before {
        assert_eq!(
            fs::read_to_string(root.join("Links.md")).unwrap(),
            "[[Other]]"
        );
        fs::write(root.join("Links.md"), "[[Old]]").unwrap();
        catalog.refresh().unwrap();
        assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
        assert_eq!(
            fs::read_to_string(root.join("Links.md")).unwrap(),
            "[[lost]]"
        );
        assert_eq!(catalog.undo_delete().unwrap(), "Keep.md");
        assert_eq!(fs::read(root.join("Keep.md")).unwrap(), b"bytes\r\n");
        assert_eq!(catalog.recovery_copies().unwrap().len(), 0);
    }
}

fn check_moved_scores(base: &Path, before: bool) {
    let dir = base.join("scores");
    if before {
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Orchard.md"), "orchard orchard orchard").unwrap();
    } else {
        fs::remove_file(dir.join("Orchard.md")).unwrap();
        fs::write(dir.join("Fruit.md"), "an orchard").unwrap();
    }
    let catalog = Arc::new(open(&dir, false)).open_catalog("scores").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let results = catalog.search("orchard", None).unwrap();
    assert_eq!(results.len(), 1);
    let first = results.first().unwrap();
    assert_eq!(
        first.item.path,
        if before { "Orchard.md" } else { "Fruit.md" }
    );
    assert_eq!(first.display_score, 100);
}

fn undo_cache(data: &Path, id: &str) -> PathBuf {
    data.join("mobile-undo")
        .join(provider_cache(data, id).file_name().unwrap())
}

fn check_undo_selection(data: &Path) {
    let dir = scratch("undo-selection");
    let id = "undo-selection";
    let reopen = || {
        let catalog = Arc::new(open(&dir, false)).open_catalog(id).unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    fs::write(dir.join("Stay.md"), "keep").unwrap();
    fs::write(dir.join("A.md"), "first\r\n").unwrap();
    fs::write(dir.join("B.md"), "second").unwrap();
    let catalog = reopen();
    catalog.delete_item("Stay.md").unwrap();
    drop(catalog);
    // Reconstruct the durable state between the intent checkpoint and delete.
    let deleted = undo_cache(data, id).join(".datalith/deleted");
    let backup = fs::read_dir(&deleted)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::copy(backup.join("Stay.md"), dir.join("Stay.md")).unwrap();
    fs::write(backup.join(".cursor"), "[1,true,0,null]").unwrap();
    let catalog = reopen();
    assert_eq!(catalog.undo_paths().unwrap(), Vec::<String>::new());
    assert_eq!(fs::read(dir.join("Stay.md")).unwrap(), b"keep");
    catalog.delete_item("A.md").unwrap();
    catalog.delete_item("B.md").unwrap();
    fs::write(dir.join("B.md"), "other").unwrap();
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    let catalog = reopen();
    assert_eq!(catalog.undo_paths().unwrap(), ["B.md", "A.md"]);
    assert_eq!(catalog.recovery_copies().unwrap().len(), 2);
    let options = catalog.undo_options().unwrap();
    let newest = options.first().unwrap();
    assert_eq!(newest.occupied_path.as_deref(), Some("B.md"));
    let older = options.last().unwrap();
    assert_eq!(older.path, "A.md");
    assert_eq!(catalog.undo_delete_by_id(&older.id).unwrap(), "A.md");
    assert!(catalog.undo_delete_by_id(&older.id).is_err());
    assert_eq!(fs::read(dir.join("A.md")).unwrap(), b"first\r\n");
    assert_eq!(fs::read(dir.join("B.md")).unwrap(), b"other");
    fs::create_dir(dir.join("Folder")).unwrap();
    fs::write(dir.join("Folder/C.md"), "third").unwrap();
    catalog.delete_item("Folder/C.md").unwrap();
    fs::remove_dir(dir.join("Folder")).unwrap();
    assert!(catalog.undo_delete().is_err());
    let options = catalog.undo_options().unwrap();
    assert_eq!(
        options.first().unwrap().missing_parent.as_deref(),
        Some("Folder")
    );
    for copy in catalog.recovery_copies().unwrap() {
        let record = Path::new(&copy.backup_path)
            .ancestors()
            .find(|p| p.join(".manifest").is_file() || p.join(".original").is_file())
            .unwrap();
        let manifest = undo_cache(data, id)
            .join(".datalith/recovery")
            .join(record.file_name().unwrap())
            .join(".manifest");
        let (_, name, items): (u64, String, serde_json::Value) =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        fs::write(manifest, serde_json::to_vec(&(1, name, items)).unwrap()).unwrap();
    }
    catalog.delete_item("Stay.md").unwrap();
    assert_eq!(catalog.undo_paths().unwrap(), ["Stay.md"]);
    assert_eq!(catalog.recovery_copies().unwrap().len(), 2);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_superseded_move() {
    let dir = scratch("pending-rename");
    for name in ["Old.md", "New.md", "Title.md"] {
        fs::write(dir.join(name), "original").unwrap();
    }
    fs::create_dir(dir.join("Folder")).unwrap();
    let links = dir.join("Links.md");
    fs::write(&links, "[[Old]] and [[New]]").unwrap();
    let reopen = || {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                lost_reply: true.into(),
                normalize: Some(|to| to.replace('é', "e\u{301}")),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog("superseded")
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    let catalog = reopen();
    assert!(catalog.rename_item("Old.md", "lost").is_err());
    drop(catalog);
    fs::write(&links, "[[External]] and [[New]]").unwrap();
    let catalog = reopen();
    let pending = catalog.pending_relocation().unwrap();
    assert_eq!(pending, ["Old.md", "lost.md", "Links.md"]);
    assert_eq!(
        catalog.rename_item("Title.md", "Named").unwrap().path,
        "Named.md"
    );
    assert_eq!(
        catalog.move_item("Named.md", "Folder").unwrap().path,
        "Folder/Named.md"
    );
    assert_eq!(catalog.pending_relocation().unwrap(), pending);
    drop(catalog);
    let catalog = reopen();
    assert_eq!(catalog.pending_relocation().unwrap(), pending);
    let renamed = catalog.rename_item("New.md", "Réunion").unwrap();
    assert_eq!(renamed.path, "Re\u{301}union.md");
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "[[External]] and [[Réunion]]"
    );
    assert_eq!(catalog.pending_relocation().unwrap(), pending);
    assert!(!catalog.acknowledge_relocation(&["stale".into()]).unwrap());
    assert!(catalog.acknowledge_relocation(&pending).unwrap());
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    fs::write(dir.join("Folder/Named.md"), "[[Named]]").unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.rename_item("Folder/Named.md", "Départ").is_err());
    let active = catalog.pending_relocation().unwrap();
    assert_eq!(
        active,
        ["Folder/Named.md", "Folder/Départ.md", "Folder/Départ.md"]
    );
    assert!(!catalog.acknowledge_relocation(&active).unwrap());
    drop(catalog);
    let catalog = reopen();
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        "[[External]] and [[Réunion]]"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Folder/De\u{301}part.md")).unwrap(),
        "[[Départ]]"
    );
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_canonical_links() {
    use datalith_mobile::{BlockContent, Destination};
    let dir = scratch("composed");
    let nfd = "Re\u{301}union.md";
    let nfc = "Réunion.md";
    let links = dir.join("Links.md");
    let text = "line\r\n[[Réunion#heading|read]] ![[Réunion.md]] \x20\r\n";
    fs::write(&links, text).unwrap();
    fs::write(dir.join("Twin.md"), "second").unwrap();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            alias: Some(("Twin.md", nfd)),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("composition").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let resolve = || {
        let doc = catalog.reader("Links.md", "[[Réunion]]");
        match &doc.blocks.first().unwrap().content {
            BlockContent::Paragraph { spans } => spans.first().and_then(|span| span.link.clone()),
            _ => None,
        }
        .unwrap()
    };
    let first = resolve();
    fs::write(dir.join(nfc), "first").unwrap();
    catalog.refresh().unwrap();
    let twins = resolve();
    assert_eq!(vault.read_text(nfc.into()).unwrap(), "first");
    assert_eq!(vault.read_text(nfd.into()).unwrap(), "second");
    let moved = catalog.rename_item(nfc, "Moved").unwrap();
    let ambiguous_result = (
        first,
        twins,
        moved.updated,
        fs::read_to_string(&links).unwrap(),
        resolve(),
    );
    drop(catalog);
    fs::remove_dir_all(&dir).unwrap();
    let dir = scratch("canonical-rename");
    let links = dir.join("Links.md");
    fs::write(&links, text).unwrap();
    fs::write(dir.join(nfd), "second").unwrap();
    let catalog = Arc::new(open(&dir, false))
        .open_catalog("canonical-rename")
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let moved = catalog.rename_item(nfd, "Moved").unwrap();
    let (first, twins, updated, unchanged, remaining) = ambiguous_result;
    assert_eq!(first, Destination::Local { path: nfd.into() });
    assert_eq!(
        twins,
        Destination::Missing {
            target: "R%C3%A9union".into()
        }
    );
    assert_eq!(updated, Vec::<String>::new());
    assert_eq!(unchanged, text);
    assert_eq!(remaining, Destination::Local { path: nfd.into() });
    assert_eq!(moved.updated, ["Links.md"]);
    assert_eq!(
        fs::read_to_string(&links).unwrap(),
        text.replace("Réunion", "Moved")
    );
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_source_ranges() {
    use datalith_mobile::BlockContent as B;
    let catalog = datalith_mobile::documentation_catalog().unwrap();
    let source = "---\r\nkey: 🌲\r\n---\r\n# 🌙 **same** and *same*\r\n\r\n> > [[Réunion|**alias**]]\r\n> ![[pic.png]]\r\n\r\n- [x] same\r\n  - child\r\n\r\n| Head | Two |\r\n| --- | --- |\r\n| [read](Page) | 🌲 |\r\n| | `code` |\r\n\r\n~~~\r\nsame\r\n~~~\r\n\r\nlast \\* &amp; text";
    let doc = catalog.reader("From.md", source);
    let units = source.encode_utf16().collect::<Vec<_>>();
    let slice = |a: u32, b: u32| {
        String::from_utf16(
            units
                .get(usize::try_from(a).unwrap()..usize::try_from(b).unwrap())
                .unwrap(),
        )
        .unwrap()
    };
    let mut seen = Vec::new();
    let mut last = 0;
    for block in doc.blocks {
        let start = block.source_start;
        let end = block.source_end;
        let raw = slice(start, end);
        assert!(start >= last && end > start, "{raw:?}");
        last = start;
        let spans = match block.content {
            B::Heading { spans, .. } => {
                assert!(raw.starts_with("# 🌙"));
                spans
            }
            B::Paragraph { spans } => spans,
            B::Item { checkbox: Some(c) } => {
                assert_eq!(c.offset, c.source_start);
                assert_eq!(slice(c.source_start, c.source_end), "[x]");
                continue;
            }
            B::Table { headers, rows } => {
                let cells = block
                    .table_cells
                    .iter()
                    .map(|r| slice(r.start, r.end).trim().to_string())
                    .collect::<Vec<_>>();
                assert_eq!(cells, ["Head", "Two", "[read](Page)", "🌲", "", "`code`"]);
                headers
                    .into_iter()
                    .chain(rows.into_iter().flatten())
                    .flatten()
                    .collect()
            }
            B::Code { .. } => {
                assert!(raw.starts_with("~~~"));
                continue;
            }
            _ => continue,
        };
        let mut previous = start;
        for span in spans {
            let text = slice(span.source_start, span.source_end);
            assert!(
                span.source_start >= previous && span.source_end <= end,
                "{raw:?}: {text:?}"
            );
            previous = span.source_end;
            if span.media.is_some() {
                assert_eq!(text, "![[pic.png]]");
            } else if span.value == "code" {
                assert_eq!(text, "`code`");
            } else if span.value == "&" {
                assert_eq!(text, "&amp;");
            } else if span.value == "*" {
                assert_eq!(text, "*");
            } else {
                assert_eq!(text, span.value);
            }
            seen.push(span.value);
        }
    }
    assert_eq!(seen.iter().filter(|s| *s == "same").count(), 3);
    for expected in ["alias", "child", "read", "🌲", "&"] {
        assert!(seen.iter().any(|s| s == expected), "{expected}: {seen:?}");
    }
}

fn check_scan_parallelism() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = scratch("parallel");
    let count = if std::env::var_os("DATALITH_MEASURE_SCAN").is_some() {
        2000
    } else {
        48
    };
    for i in 0..count {
        fs::write(dir.join(format!("{i}.md")), format!("orchard tree{i}")).unwrap();
    }
    let probe = Arc::new(ReadProbe::default());
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            reads: Arc::clone(&reads),
            ..Directory::default()
        }),
        false,
    ));
    let now = std::time::Instant::now();
    let catalog = vault.open_catalog("parallel").unwrap();
    while catalog.state() == IndexState::Loading {
        assert!(now.elapsed().as_secs() < 90);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(catalog.state(), IndexState::Ready);
    let elapsed = now.elapsed();
    assert_eq!(reads.swap(0, Relaxed), count);
    let start = std::time::Instant::now();
    catalog.refresh().unwrap();
    let peak = probe.peak.load(Relaxed);
    eprintln!(
        "READ PROBE {count} notes, peak {peak}, open {elapsed:?}, refresh {:?}",
        start.elapsed()
    );
    assert_eq!(reads.load(Relaxed), count);
    assert!((2..=8).contains(&peak));
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_creation_dates() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = scratch("creation");
    for name in ["A.md", "B.md", "C.md"] {
        fs::write(dir.join(name), name).unwrap();
    }
    let reads = Arc::default();
    let reopen = |creation| {
        let vault = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                revisions: true,
                reads: Arc::clone(&reads),
                creation,
                ..Directory::default()
            }),
            false,
        ));
        let catalog = vault.clone().open_catalog("creation").unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        (vault, catalog)
    };
    let dates = |catalog: &Arc<MobileCatalog>, filter: &str| {
        let source = format!(
            "{filter}\nviews: [{{type: table, name: Dates, order: [file.name, file.ctime], sort: [{{property: file.ctime, direction: DESC}}]}}]"
        );
        base(catalog, &source, None, BaseState::Ready).rows(0, 3)
    };
    // A previous cache represented every missing creation time with zero.
    let old = reopen(Some(|_| Some(0)));
    assert_eq!(
        dates(&old.1, "")
            .first()
            .unwrap()
            .cells
            .get(1)
            .unwrap()
            .text,
        "1970-01-01 00:00:00"
    );
    drop(old);
    reads.store(0, Relaxed);
    let (vault, catalog) = reopen(Some(|path| {
        if path.ends_with("B.md") {
            Some(1_704_067_200_000_000_000)
        } else if path.ends_with("A.md") {
            Some(1_672_531_200_000_000_000)
        } else {
            None
        }
    }));
    assert_eq!(reads.load(Relaxed), 0);
    let rows = dates(&catalog, "");
    assert_eq!(rows.first().unwrap().path, "B.md");
    assert_eq!(
        rows.first().unwrap().cells.get(1).unwrap().text,
        "2024-01-01 00:00:00"
    );
    assert_eq!(
        rows.get(1).unwrap().cells.get(1).unwrap().text,
        "2023-01-01 00:00:00"
    );
    let empty = &rows.last().unwrap().cells.get(1).unwrap();
    assert_eq!(empty.value_type, datalith_mobile::BaseValueType::Empty);
    assert!(empty.raw.is_empty() && empty.text.is_empty());
    assert_eq!(
        dates(&catalog, "filters: 'file.ctime == null'")
            .first()
            .unwrap()
            .path,
        "C.md"
    );
    assert_eq!(
        dates(&catalog, "filters: 'file.ctime < \"2024-01-01\"'").len(),
        1
    );
    vault.save("B.md".into(), "B.md".into(), "edit").unwrap();
    assert_eq!(
        dates(&catalog, "")
            .first()
            .unwrap()
            .cells
            .get(1)
            .unwrap()
            .text,
        "2024-01-01 00:00:00"
    );
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_provider_dates() {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, UNIX_EPOCH};

    let dir = scratch("provider-dates");
    let note = dir.join("Note.md");
    fs::write(&note, "unchanged").unwrap();
    fs::write(dir.join("Image.png"), [0; 31]).unwrap();
    let stamp = |seconds| {
        fs::File::open(&note)
            .unwrap()
            .set_modified(
                UNIX_EPOCH
                    .checked_add(Duration::from_secs(seconds))
                    .unwrap(),
            )
            .unwrap();
    };
    stamp(1_704_067_200);
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(Arc::new(ReadProbe {
                dates: true,
                ..ReadProbe::default()
            })),
            reads: Arc::clone(&reads),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("provider-dates").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let check = |date: &str| {
        let source = "views: [{type: table, name: Dates, order: [file.name, file.mtime, file.size], sort: [{property: file.name}]}]";
        let rows = base(&catalog, source, None, BaseState::Ready).rows(0, 2);
        let image = rows.first().unwrap();
        let note = rows.get(1).unwrap();
        assert_eq!(image.cells.get(2).unwrap().raw, "31");
        assert!(note.cells.get(1).unwrap().raw.starts_with(date));
    };
    check("2024-01-01");
    stamp(1_704_153_600);
    catalog.refresh().unwrap();
    check("2024-01-02");
    reads.store(0, Relaxed);
    catalog.refresh().unwrap();
    assert_eq!(reads.load(Relaxed), 1);
    vault
        .save("Note.md".into(), "unchanged".into(), "edited")
        .unwrap();
    let recent = r#"filters: 'file.mtime > now() - "1 day"'
views: [{type: table, name: Recent, order: [file.size]}]"#;
    let rows = base(&catalog, recent, None, BaseState::Ready).rows(0, 2);
    let edited = rows.iter().find(|row| row.path == "Note.md").unwrap();
    assert_eq!(edited.cells.first().unwrap().raw, "6");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_weak_metadata() {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, Instant};
    let dir = scratch("weak");
    let count: usize = if std::env::var_os("DATALITH_MEASURE_SCAN").is_some() {
        2000
    } else {
        48
    };
    for i in 0..count.saturating_sub(4) {
        fs::write(dir.join(format!("{i}.md")), "orchard").unwrap();
    }
    for name in ["same", "dated", "gone", "size"] {
        fs::write(dir.join(format!("{name}.md")), name).unwrap();
    }
    let reads = Arc::default();
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(Arc::new(ReadProbe {
                weak: true,
                ..ReadProbe::default()
            })),
            reads: Arc::clone(&reads),
            ..Directory::default()
        }),
        false,
    ));
    let now = Instant::now();
    let catalog = vault.clone().open_catalog("weak").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(reads.swap(0, Relaxed), count);
    let elapsed = now.elapsed();
    catalog.set_verification_paused(true);
    let start = Instant::now();
    catalog.refresh().unwrap();
    eprintln!(
        "WEAK PROBE {count} notes, open {elapsed:?}, refresh {:?}",
        start.elapsed()
    );
    assert_eq!(reads.load(Relaxed), 0);
    assert_eq!(
        catalog.verification_remaining().remaining,
        u64::try_from(count).unwrap()
    );
    assert_eq!(
        catalog.verification_remaining().state,
        datalith_mobile::VerificationState::Paused
    );
    let original = dir.join("same.md").metadata().unwrap().modified().unwrap();
    fs::write(dir.join("same.md"), "pear").unwrap();
    fs::File::options()
        .write(true)
        .open(dir.join("same.md"))
        .unwrap()
        .set_modified(original)
        .unwrap();
    fs::write(dir.join("size.md"), "blueberry").unwrap();
    fs::write(dir.join("dated.md"), "melon").unwrap();
    fs::File::options()
        .write(true)
        .open(dir.join("dated.md"))
        .unwrap()
        .set_modified(
            std::time::UNIX_EPOCH
                .checked_add(Duration::from_secs(60))
                .unwrap(),
        )
        .unwrap();
    fs::remove_file(dir.join("gone.md")).unwrap();
    fs::write(dir.join("new.md"), "apple").unwrap();
    catalog.refresh().unwrap();
    assert_eq!(catalog.state(), IndexState::Ready);
    assert_eq!(reads.load(Relaxed), 3);
    for term in ["apple", "blueberry", "melon", "same"] {
        assert_eq!(catalog.search(term, None).unwrap().len(), 1);
    }
    assert!(catalog.search("gone", None).unwrap().is_empty());
    assert!(matches!(
        vault.save("same.md".into(), "same".into(), "lost"),
        Err(VaultError::Conflict)
    ));
    assert_eq!(fs::read(dir.join("same.md")).unwrap(), b"pear");
    assert_eq!(reads.swap(0, Relaxed), 4);
    check_verification_run(&catalog, &vault, &reads);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_verification_run(
    catalog: &MobileCatalog,
    vault: &MobileVault,
    reads: &std::sync::atomic::AtomicUsize,
) {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, Instant};
    catalog.set_verification_paused(false);
    let started = Instant::now();
    while reads.load(Relaxed) < 3 {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    catalog.set_verification_paused(true);
    std::thread::sleep(Duration::from_millis(100));
    let stopped = reads.load(Relaxed);
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(reads.load(Relaxed), stopped);
    assert!(catalog.verification_remaining().remaining > 0);
    vault
        .save("0.md".into(), "orchard".into(), "banana")
        .unwrap();
    catalog.set_verification_paused(false);
    while catalog.verification_remaining().remaining > 0 {
        assert!(started.elapsed() < Duration::from_secs(70));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        catalog.verification_remaining().state,
        datalith_mobile::VerificationState::Finished
    );
    eprintln!("WEAK VERIFIED {:?}", started.elapsed());
    assert_eq!(catalog.search("pear", None).unwrap().len(), 1);
    assert_eq!(catalog.search("banana", None).unwrap().len(), 1);
    assert!(
        catalog
            .search("same", None)
            .unwrap()
            .iter()
            .all(|hit| !hit.snippet.contains("same"))
    );
    assert_eq!(catalog.state(), IndexState::Ready);
}

fn check_verification_cursor() {
    use datalith_mobile::VerificationState;
    use std::time::{Duration, Instant};
    let dir = scratch("verify-resume");
    for i in 0..64 {
        fs::write(dir.join(format!("{i:02}.md")), "fruit").unwrap();
    }
    let probe = Arc::new(ReadProbe {
        weak: true,
        ..ReadProbe::default()
    });
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("resume").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    probe.paths.lock().unwrap().clear();
    catalog.refresh().unwrap();
    assert_eq!(
        catalog.verification_remaining().state,
        VerificationState::NotStarted
    );
    let start = Instant::now();
    while catalog.verification_remaining().remaining > 54 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        catalog.verification_remaining().state,
        VerificationState::Running
    );
    catalog.set_verification_paused(true);
    drop(catalog);
    // Every outstanding callback owns the session. Wait until only this
    // test retains it before counting reads from the next opening.
    while Arc::strong_count(&vault) != 1 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }
    probe.paths.lock().unwrap().clear();
    let catalog = vault.open_catalog("resume").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(catalog.verification_remaining().remaining, 64);
    while catalog.verification_remaining().remaining > 0 {
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(5));
    }
    let paths = probe.paths.lock().unwrap().clone();
    assert_eq!(paths.len(), 64);
    assert_eq!(
        paths
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        64
    );
    assert_eq!(catalog.skipped_files(), Vec::<String>::new());
    assert!(paths.iter().take(4).all(|p| p.as_str() < "60.md"));
    assert!(paths.contains(&"63.md".to_string()));
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_verification_save() {
    use std::time::{Duration, Instant};
    let dir = scratch("verify-save");
    let file = dir.join("race.md");
    fs::write(&file, "pear").unwrap();
    let time = file.metadata().unwrap().modified().unwrap();
    let probe = Arc::new(ReadProbe {
        weak: true,
        ..ReadProbe::default()
    });
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("verify-save").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    fs::write(&file, "plum").unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let hold = Arc::new(std::sync::Barrier::new(2));
    *probe.hold.lock().unwrap() = Some(hold.clone());
    catalog.refresh().unwrap();
    hold.wait();
    vault
        .save("race.md".into(), "plum".into(), "banana")
        .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    hold.wait();
    let start = Instant::now();
    while catalog.verification_remaining().remaining > 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(catalog.search("plum", None).unwrap().is_empty());
    assert_eq!(catalog.search("banana", None).unwrap().len(), 1);
    assert_eq!(fs::read(file).unwrap(), b"banana");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_paused_callback() {
    use datalith_mobile::VerificationState;
    use std::time::{Duration, Instant};
    let dir = scratch("verify-flight");
    for i in 0..8 {
        fs::write(dir.join(format!("{i}.md")), "fruit").unwrap();
    }
    let probe = Arc::new(ReadProbe {
        weak: true,
        ..ReadProbe::default()
    });
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.open_catalog("verify-flight").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let hold = Arc::new(std::sync::Barrier::new(2));
    *probe.hold.lock().unwrap() = Some(hold.clone());
    catalog.refresh().unwrap();
    hold.wait();
    catalog.set_verification_paused(true);
    assert_eq!(
        catalog.verification_remaining().state,
        VerificationState::Paused
    );
    catalog.set_verification_paused(false);
    let start = Instant::now();
    while catalog.verification_remaining().remaining > 1 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    hold.wait();
    while catalog.verification_remaining().remaining > 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(catalog.skipped_files(), Vec::<String>::new());
    assert_eq!(catalog.search("fruit", None).unwrap().len(), 8);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_extensionless_links() {
    let dir = scratch("extensionless");
    for folder in ["Home", "Projects"] {
        fs::create_dir(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("Index.md"), folder).unwrap();
    }
    for file in ["Courses.todotxt", "Planning.base"] {
        fs::write(dir.join(file), "").unwrap();
    }
    let links = dir.join("Links.md");
    fs::write(&links, "[[Courses]] [[Planning|Plan]] [[Index]]").unwrap();
    let catalog = Arc::new(open(&dir, false))
        .open_catalog("extensionless")
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let list = catalog.rename_item("Courses.todotxt", "Reading").unwrap();
    let base = catalog.rename_item("Planning.base", "Schedule").unwrap();
    let index = catalog.rename_item("Home/Index.md", "Start").unwrap();
    assert_eq!(
        (
            list.updated,
            base.updated,
            index.failed,
            fs::read_to_string(&links).unwrap()
        ),
        (
            vec!["Links.md".into()],
            vec!["Links.md".into()],
            vec!["Links.md".into()],
            "[[Reading]] [[Schedule|Plan]] [[Index]]".into()
        )
    );
    assert!(list.failed.is_empty() && base.failed.is_empty() && index.updated.is_empty());
    let files = ["Reading.todotxt", "Schedule.base"].map(String::from);
    for (name, expected) in [
        ("Reading", "Reading.todotxt"),
        ("Schedule", "Schedule.base"),
    ] {
        assert_eq!(
            datalith_mobile::link_path(&files, "Links.md", name).as_deref(),
            Some(expected)
        );
    }
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_dismissed_move() {
    let dir = scratch("dismiss-move");
    fs::write(dir.join("Old.md"), "original").unwrap();
    let links = dir.join("Links.md");
    fs::write(&links, "[[Old]]").unwrap();
    let reopen = || {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                lost_reply: true.into(),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog("dismiss-move")
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    let catalog = reopen();
    assert!(catalog.rename_item("Old.md", "lost").is_err());
    let active = catalog.pending_relocation().unwrap();
    assert_eq!(active, ["Old.md", "lost.md", "Links.md"]);
    assert!(!catalog.acknowledge_relocation(&active).unwrap());
    drop(catalog);
    fs::write(&links, "[[External]]").unwrap();
    let catalog = reopen();
    assert_eq!(catalog.pending_relocation().unwrap(), active);
    assert!(!catalog.acknowledge_relocation(&["stale".into()]).unwrap());
    assert!(catalog.acknowledge_relocation(&active).unwrap());
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    drop(catalog);
    fs::write(&links, "[[Old]]").unwrap();
    let catalog = reopen();
    assert_eq!(catalog.pending_relocation().unwrap(), Vec::<String>::new());
    assert_eq!(fs::read_to_string(links).unwrap(), "[[Old]]");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_private_exports(base: &Path, data: &Path, before: bool) {
    use datalith_mobile::private_recovery_copies;
    let id = "unreachable";
    assert_eq!(private_recovery_copies("absent").unwrap().len(), 0);
    assert!(!provider_cache(data, "absent").exists());
    let root = base.join(id);
    if before {
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Restore.md"), "0123456789").unwrap();
        fs::write(root.join("Undo.md"), "untouched\r\n").unwrap();
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: root.clone(),
                interrupt: true.into(),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog(id)
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog.delete_item("Restore.md").unwrap();
        assert!(catalog.undo_delete().is_err());
        catalog.delete_item("Undo.md").unwrap();
        assert_eq!(private_recovery_copies(id).unwrap().len(), 2);
        let lock = fs::File::open(provider_cache(data, id).join("operations.lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(private_recovery_copies(id).is_err());
        drop(lock);
        assert_eq!(catalog.undo_paths().unwrap(), ["Undo.md", "Restore.md"]);
        drop(catalog);
        fs::rename(&root, base.join("revoked")).unwrap();
    }
    assert!(!root.exists());
    let copies = private_recovery_copies(id).unwrap();
    assert_eq!(copies.len(), 2);
    for copy in copies {
        let path = PathBuf::from(&copy.backup_path);
        assert!(path.starts_with(data));
        let cursor = if copy.in_recovery {
            undo_cache(data, id)
                .join(".datalith/recovery")
                .join(path.parent().unwrap().file_name().unwrap())
                .join(".cursor")
        } else {
            path.parent().unwrap().join(".cursor")
        };
        let checkpoint = fs::read(&cursor).unwrap();
        if copy.in_recovery {
            assert_eq!(copy.original_path, "Restore.md");
            assert_eq!(fs::read(path).unwrap(), b"0123456789");
        } else {
            assert_eq!(copy.original_path, "Undo.md");
            assert_eq!(fs::read(path).unwrap(), b"untouched\r\n");
        }
        assert_eq!(private_recovery_copies(id).unwrap().len(), 2);
        assert_eq!(fs::read(cursor).unwrap(), checkpoint);
    }
}

use datalith_mobile::{BaseRequest, BaseState};
fn base(
    catalog: &Arc<MobileCatalog>,
    source: &str,
    selected: Option<&str>,
    state: BaseState,
) -> Arc<BaseRequest> {
    let request = catalog
        .clone()
        .base_view(source.into(), selected.map(String::from));
    let now = std::time::Instant::now();
    while request.state() == BaseState::Loading {
        assert!(now.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(request.state(), state, "{:?}", request.issue());
    request
}

fn check_base_window(catalog: &Arc<MobileCatalog>) {
    let source = "views: [{type: table, name: Notes, order: [file.name, rating, file.size], sort: [{property: file.name}]}]";
    let stale = catalog.clone().base_view(source.into(), None);
    stale.cancel();
    assert_eq!(stale.state(), BaseState::Cancelled);
    let start = std::time::Instant::now();
    let request = base(catalog, source, None, BaseState::Ready);
    let query = start.elapsed();
    assert_eq!(request.info().unwrap().count, 2000);
    let start = std::time::Instant::now();
    let first = request.rows(0, 2000);
    eprintln!(
        "2000 notes, Base query {query:?}, page of 128 {:?}",
        start.elapsed()
    );
    assert_eq!(first.len(), 128);
    assert_eq!(first.first().unwrap().path, "Note0.md");
    assert_eq!(request.rows(1997, 128).len(), 3);
    assert!(request.rows(u32::MAX, 1).is_empty());
    assert!(stale.rows(0, 1).is_empty());
    request.cancel();
    assert!(request.info().is_none());
}

fn check_bases() {
    use datalith_mobile::{BaseKind, BaseValueType, Destination};
    check_creation_dates();
    check_provider_dates();
    let dir = scratch("bases");
    fs::write(
        dir.join("A.md"),
        "---\nrating: 4.123456\nflag: true\nstatus: Open\nref: '[[B|Other]]'\nitems: [1,2]\n---\n",
    )
    .unwrap();
    fs::write(dir.join("B.md"), "---\nrating: 2\n---\n").unwrap();
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    let source = r"formulas: {twice: 'rating * 2'}
properties: {rating: {displayName: Rating}}
views:
  - type: table
    name: Sorted
    order: [file.name, rating, flag, ref, items, formula.twice]
    groupBy: {property: status}
    summaries: {rating: Sum}
    limit: 1
  - type: list
    name: None
    markers: numbers
    filters: 'rating > 90'
  - type: graph
    name: Network";
    check_graph(&catalog, source);
    let request = base(&catalog, source, None, BaseState::Ready);
    assert_eq!(request.views().len(), 3);
    assert_eq!(request.views().last().unwrap().kind, BaseKind::Graph);
    let info = request.info().unwrap();
    assert_eq!((info.count, info.total, info.omitted), (1, 2, 1));
    assert_eq!(info.columns.get(1).unwrap().label, "Rating");
    assert_eq!(info.summaries.first().unwrap().text, "6.123");
    assert_eq!(request.groups(0, 1).first().unwrap().label, "Open");
    let row = request.rows(0, 1).pop().unwrap();
    assert_eq!(row.path, "A.md");
    let cells = &row.cells;
    assert!(!cells.first().unwrap().editable);
    assert_eq!(cells.get(1).unwrap().raw, "4.123456");
    assert_eq!(cells.get(1).unwrap().text, "4.123");
    assert!(cells.get(1).unwrap().editable);
    assert_eq!(cells.get(2).unwrap().value_type, BaseValueType::Boolean);
    assert_eq!(
        cells.get(3).unwrap().links.first().unwrap().destination,
        Destination::Local {
            path: "B.md".into()
        }
    );
    assert_eq!(cells.get(3).unwrap().text, "Other");
    assert!(!cells.get(4).unwrap().editable);
    assert!(!cells.last().unwrap().editable);
    assert_eq!(cells.last().unwrap().text, "8.247");
    let empty = base(&catalog, source, Some("None"), BaseState::Empty);
    assert_eq!(empty.info().unwrap().markers.as_deref(), Some("numbers"));
    assert_eq!(
        base(&catalog, source, Some("Network"), BaseState::UnknownView)
            .views()
            .len(),
        3
    );
    assert_eq!(
        base(
            &catalog,
            "views:\n  - type: pivot\n    name: Bad",
            None,
            BaseState::UnknownView
        )
        .issue()
        .unwrap()
        .line,
        2
    );
    assert!(
        base(&catalog, "views: [", None, BaseState::Invalid)
            .issue()
            .unwrap()
            .line
            > 0
    );
    check_cell_edits(&request, &dir);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_cell_edits(request: &BaseRequest, dir: &Path) {
    let file = dir.join("A.md");
    let original = fs::read_to_string(&file).unwrap();
    assert_eq!(
        request.cell_error(0, 1, "not a rating").as_deref(),
        Some("Rating must be a number")
    );
    assert!(request.cell_error(0, 2, "1").is_some());
    for col in [0, 4, 5] {
        assert!(matches!(
            request.edit_cell(0, col, original.clone(), ""),
            Err(VaultError::ReadOnly)
        ));
    }
    assert!(matches!(
        request.edit_cell(0, 1, original.replace("4.123456", "4"), "7"),
        Err(VaultError::Conflict)
    ));
    let change = request.edit_cell(0, 1, original.clone(), "5").unwrap();
    assert_eq!(change.path(), "A.md");
    assert_eq!(change.original(), original);
    assert_eq!(change.source(), original.replace("4.123456", "5"));
    let theirs = format!("{original}external edit");
    fs::write(&file, &theirs).unwrap();
    assert!(matches!(change.save(), Err(VaultError::Conflict)));
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
    fs::write(&file, &original).unwrap();
    change.save().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), change.source());
    change.undo().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    let flag = request.edit_cell(0, 2, original.clone(), "false").unwrap();
    flag.save().unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        original.replace("true", "false")
    );
    fs::write(&file, &theirs).unwrap();
    assert!(matches!(flag.undo(), Err(VaultError::Conflict)));
    assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
}

fn check_cell_spaces() {
    let dir = scratch("cell-spaces");
    let file = dir.join("A.md");
    let original = "---\r\nvide:\r\nstatus: lu\r\n---\r\nBody";
    fs::write(&file, original).unwrap();
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    let request = base(
        &catalog,
        "views: [{type: table, name: Notes, order: [vide, status]}]",
        None,
        BaseState::Ready,
    );
    let empty = request.edit_cell(0, 0, original.into(), " ").unwrap();
    assert_eq!(empty.source(), original);
    empty.save().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let modified = file.metadata().unwrap().modified().unwrap();
    let edit = request.edit_cell(0, 1, original.into(), "lu ").unwrap();
    assert_eq!(edit.source(), original);
    edit.save().unwrap();
    assert_eq!(file.metadata().unwrap().modified().unwrap(), modified);
    edit.undo().unwrap();
    assert_eq!(file.metadata().unwrap().modified().unwrap(), modified);

    let changed = request
        .edit_cell(0, 1, original.into(), " en  cours ")
        .unwrap();
    changed.save().unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        original.replace("lu", "\"en  cours\"")
    );
    assert!(matches!(edit.save(), Err(VaultError::Conflict)));
    assert!(matches!(edit.undo(), Err(VaultError::Conflict)));
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn points_to_the_unfinished_key_before_the_next_field() {
    let draft = "views:\n  - type: table\n    so\n    name: Inventory\n";
    let issue = datalith_mobile::validate_base(draft).unwrap();
    assert_eq!((issue.line, issue.column), (3, 5), "{}", issue.message);
}

#[test]
fn locates_yaml_and_semantic_errors() {
    use datalith_mobile::validate_base;
    let source = "views:\n  - type: table\n    name: One\n    limit: 1\n  - type: list\n    name: Two\n    limit: 0";
    let issue = validate_base(source).unwrap();
    assert_eq!((issue.line, issue.column), (7, 5));
    assert!(issue.message.contains("limit"));
    assert_eq!(
        validate_base("views:\n  - type: nope\n    name: T")
            .unwrap()
            .line,
        2
    );
    let invalid = "views:\n  - type: table\n    name: T\n    order: [file.name, formula.missing]";
    assert_eq!(validate_base(invalid).unwrap().line, 4);
    assert!(
        validate_base(include_str!(
            "../../../docs/vault/examples/bases/Library.base"
        ))
        .is_none()
    );
    assert!(validate_base(include_str!("../../../docs/vault/Overview.base")).is_none());
}

#[test]
fn guarded_definition_preserves_drafts_and_recovers_invalid_original() {
    let dir = scratch("definition");
    let file = dir.join("View.base");
    let original = "views: [\r\n# draft";
    let edited = "# keep é\r\nviews: [{type: list, name: 'Books'}]\r\n";
    fs::write(&file, original).unwrap();
    let vault = Arc::new(open(&dir, false));
    let prepare = |source: &str| {
        vault
            .clone()
            .edit_base("View.base".into(), original.into(), source.into())
    };
    assert!(prepare("").is_err());
    assert!(prepare("views: [").is_err());
    assert!(
        vault
            .clone()
            .edit_base("A.md".into(), original.into(), edited.into())
            .is_err()
    );
    assert!(matches!(
        Arc::new(open(&dir, true)).edit_base("View.base".into(), original.into(), edited.into()),
        Err(VaultError::ReadOnly)
    ));
    let change = prepare(edited).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    change.save().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), edited);
    change.undo().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    fs::write(&file, "external").unwrap();
    assert!(matches!(change.save(), Err(VaultError::Conflict)));
    assert_eq!(change.source(), edited);
    assert_eq!(fs::read_to_string(&file).unwrap(), "external");
    fs::remove_dir_all(dir).unwrap();
}

fn check_unfinished_definition() {
    let dir = scratch("unfinished-base");
    let path = "Draft.base";
    let original = "views: [{type: list, name: Notes}]\n";
    let draft = "# À finir\r\nviews:\r\n  - type: piv\r\n    name: Suivi\r\n";
    let repaired = draft.replace("piv", "table");
    fs::write(dir.join(path), original).unwrap();
    let issue = datalith_mobile::validate_base(draft).unwrap();
    assert_eq!(issue.line, 3);
    open(&dir, false)
        .save(path.into(), original.into(), draft)
        .unwrap();
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    let reopened = vault.read_text(path.into()).unwrap();
    assert_eq!(reopened, draft);
    let request = base(&catalog, &reopened, None, BaseState::UnknownView);
    assert_eq!(request.issue().unwrap().message, issue.message);
    assert_eq!(request.issue().unwrap().line, 3);
    vault
        .clone()
        .edit_base(path.into(), reopened, repaired.clone())
        .unwrap()
        .save()
        .unwrap();
    let saved = vault.read_text(path.into()).unwrap();
    assert_eq!(saved, repaired);
    let ready = base(&catalog, &saved, None, BaseState::Ready);
    assert_eq!(ready.views().first().unwrap().name, "Suivi");
    drop(ready);
    drop(request);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_cards() {
    use datalith_mobile::{BaseValueType, Destination};
    let dir = scratch("board");
    let folder = dir.join("Books");
    fs::create_dir(&folder).unwrap();
    let original = "---\r\nstatus: Todo # keep\r\ncover: '![[Art%20One.png|100]]'\r\n---\r\nA";
    fs::write(folder.join("A.md"), original).unwrap();
    fs::write(folder.join("Art One.png"), b"image").unwrap();
    fs::write(
        dir.join("B.md"),
        "---\nstatus: Done\ncover: 'https://example.org/a.png'\n---\nB",
    )
    .unwrap();
    fs::write(dir.join("New Note.md"), "unrelated").unwrap();
    let source = r#"filters: 'file.ext == "md"'
formulas: {points: 'file.size * 2'}
views:
  - {type: cards, name: Books, image: cover, imageFit: contain, cardSize: 211}
  - {type: kanban, name: Board, groupBy: {property: status}, image: cover, columnWidth: 300}
  - {type: kanban, name: Folder, groupBy: {property: file.folder}}
  - {type: kanban, name: Formula, groupBy: {property: formula.points}}"#;
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.open_catalog(&dir.to_string_lossy()).unwrap();
    let cards = base(&catalog, source, None, BaseState::Ready);
    let layout = cards.card_layout().unwrap();
    assert!(layout.contain);
    assert!((layout.width - 211.0).abs() < f32::EPSILON);
    let board = base(&catalog, source, Some("Board"), BaseState::Ready);
    assert!((board.card_layout().unwrap().width - 300.0).abs() < f32::EPSILON);
    assert_eq!(board.info().unwrap().group_count, 3);
    let rows = board.rows(0, 3);
    assert!(matches!(
        rows.first().unwrap().image,
        Some(Destination::External { .. })
    ));
    assert_eq!(
        rows.get(1).unwrap().image,
        Some(Destination::Local {
            path: "Books/Art One.png".into()
        })
    );
    assert_eq!(
        catalog.image_bytes("Books/Art One.png".into()).unwrap(),
        b"image"
    );
    let target = board.board_column(0).unwrap();
    assert_eq!(
        (target.property.as_str(), target.raw.as_str()),
        ("status", "Done")
    );
    assert_eq!(target.value_type, BaseValueType::Text);
    assert!(board.move_card_error(1, 1).is_some());
    assert!(board.move_card_error(1, 0).is_none());
    let change = board.move_card(1, 0, original.into()).unwrap();
    assert_eq!(change.source(), original.replace("Todo", "\"Done\""));
    change.save().unwrap();
    assert_eq!(
        fs::read_to_string(folder.join("A.md")).unwrap(),
        change.source()
    );
    change.undo().unwrap();
    assert_eq!(
        board.board_column(2).unwrap().value_type,
        BaseValueType::Empty
    );
    let clear = board.move_card(1, 2, original.into()).unwrap();
    assert_eq!(clear.source(), original.replace("status: Todo", ""));
    let new = board.create_card(0).unwrap();
    assert_ne!(new, "New Note.md");
    assert_eq!(
        fs::read_to_string(dir.join(&new)).unwrap(),
        "---\n\"status\": \"Done\"\n---\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("New Note.md")).unwrap(),
        "unrelated"
    );
    let refreshed = base(&catalog, source, Some("Board"), BaseState::Ready);
    assert_eq!(refreshed.groups(0, 1).first().unwrap().count, 2);
    let formula = base(&catalog, source, Some("Formula"), BaseState::Ready);
    assert!(formula.move_card_error(0, 1).unwrap().contains("Formula"));
    assert!(formula.create_card(0).is_err());
    let folders = base(&catalog, source, Some("Folder"), BaseState::Ready);
    let col = (0..folders.info().unwrap().group_count)
        .find(|i| folders.board_column(*i).unwrap().folder.as_deref() == Some("Books"))
        .unwrap();
    let names = base(
        &catalog,
        &source.replace("file.folder", "file.name"),
        Some("Folder"),
        BaseState::Ready,
    );
    assert!(names.move_card_error(0, 0).unwrap().contains("File"));
    assert!(names.move_card(0, 0, original.into()).is_err());
    assert_eq!(folders.create_card(col).unwrap(), "Books/New Note.md");
    let scoped = check_filtered_cards(&catalog, &dir);
    fs::rename(&folder, dir.join("Moved")).unwrap();
    assert!(folders.create_card(col).is_err());
    assert!(scoped.create_card(0).is_err());
    fs::remove_dir_all(dir).unwrap();
}

fn check_filtered_cards(catalog: &Arc<MobileCatalog>, dir: &Path) -> Arc<BaseRequest> {
    let filtered = |global: &str, local: &str| {
        let yaml = format!(
            "filters: {global}
views:
  - type: kanban
    name: Board
    groupBy: {{property: status}}
    filters: {local}"
        );
        base(catalog, &yaml, None, BaseState::Ready)
    };
    let books = r#"'file.inFolder("Books")'"#;
    let markdown = r#"'file.ext == "md"'"#;
    let scoped = filtered(books, markdown);
    for request in [&scoped, &filtered(markdown, books)] {
        let column = (0..request.info().unwrap().group_count)
            .find(|i| request.board_column(*i).unwrap().raw == "Todo")
            .unwrap();
        let path = request.create_card(column).unwrap();
        assert_eq!(Path::new(&path).parent(), Some(Path::new("Books")));
        assert_eq!(
            fs::read_to_string(dir.join(path)).unwrap(),
            "---\n\"status\": \"Todo\"\n---\n"
        );
    }
    let either = filtered(&format!("{{or: [{books}, {markdown}]}}"), "null");
    assert!(!either.create_card(0).unwrap().contains('/'));
    scoped
}

mod ranges {
    use datalith_mobile::{BlockContent, MobileCatalog, NoteSpan};

    fn inspect(catalog: &MobileCatalog, source: &str) -> Vec<NoteSpan> {
        let units = source.encode_utf16().collect::<Vec<_>>();
        let check = |start: u32, end: u32| {
            let range = usize::try_from(start).unwrap()..usize::try_from(end).unwrap();
            for boundary in [range.start, range.end] {
                assert!(
                    units
                        .get(..boundary)
                        .is_some_and(|s| String::from_utf16(s).is_ok())
                );
            }
            assert!(
                units
                    .get(range.clone())
                    .is_some_and(|s| String::from_utf16(s).is_ok()),
                "{range:?} in {source:?}"
            );
        };
        let mut spans = Vec::new();
        for block in catalog.reader("From.md", source).blocks {
            check(block.source_start, block.source_end);
            for cell in block.table_cells {
                check(cell.start, cell.end);
            }
            match block.content {
                BlockContent::Heading { spans: s, .. } | BlockContent::Paragraph { spans: s } => {
                    spans.extend(s);
                }
                BlockContent::Table { headers, rows } => spans.extend(
                    headers
                        .into_iter()
                        .chain(rows.into_iter().flatten())
                        .flatten(),
                ),
                BlockContent::Item { checkbox: Some(c) } => check(c.source_start, c.source_end),
                _ => {}
            }
        }
        for span in &spans {
            check(span.source_start, span.source_end);
        }
        spans
    }

    pub fn check(catalog: &MobileCatalog) {
        let source = "| 🌲 | 2 |\r\n|---|---|\r\n| [[Note\\|Name]] | ![[photo.png\\|200]] |";
        let spans = inspect(catalog, source);
        let slice = |s: &NoteSpan| {
            String::from_utf16(
                source
                    .encode_utf16()
                    .collect::<Vec<_>>()
                    .get(
                        usize::try_from(s.source_start).unwrap()
                            ..usize::try_from(s.source_end).unwrap(),
                    )
                    .unwrap(),
            )
            .unwrap()
        };
        assert!(
            spans.iter().any(|s| s.wiki && slice(s) == "Name"),
            "{spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|s| s.embed && slice(s) == "![[photo.png\\|200]]"),
            "{spans:?}"
        );
        let fragments = [
            "[[Note\\|Name]]",
            "![[photo.png\\|200]]",
            "[[a)]]",
            "[[:)]]",
            "[[a]b]]",
            "[[🌲|🪐]]",
            "[[Note|**bold**]]",
            "[a [b](q)](z)",
            "[![alt](pic.png)](a)",
            "\\[",
            "\\|",
            "|",
            "🤸🏿‍♂️",
            "[[",
            "![[",
            "%E2%81",
            "\\",
            "a]]",
            "()",
            "*",
            "\r\n",
        ];
        for a in fragments {
            for b in fragments {
                for newline in ["\n", "\r\n"] {
                    for prefix in [
                        "| 1 | 2 |\n|---|---|\n| ",
                        "- [ ] ",
                        "> > deep\n> ",
                        "# ",
                        "---\na: 2\n---\n",
                        "",
                    ] {
                        let source = format!("{prefix}🌲 {a}{b} | 🌲 |\n").replace('\n', newline);
                        inspect(catalog, &source);
                    }
                }
            }
        }
    }
}

#[test]
fn raw_conflict_copies_preserve_both_versions() {
    let dir = scratch("raw-copy");
    fs::create_dir(dir.join("Here")).unwrap();
    let vault = open(&dir, false);
    for name in ["Photo.png", "Draft.md", "Paper.pdf"] {
        let path = format!("Here/{name}");
        let bytes = [255, 0, 254, 1];
        fs::write(dir.join(&path), [0, 255, 1]).unwrap();
        let copy = vault.save_copy_bytes(&path, bytes.to_vec()).unwrap();
        assert_ne!(copy, path);
        assert!(copy.starts_with("Here/"));
        assert_eq!(fs::read(dir.join(&copy)).unwrap(), bytes);
        let another = vault
            .save_copy_bytes(&format!("Here/Gone/{name}"), vec![1, 2])
            .unwrap();
        assert_ne!(another, copy);
        assert_eq!(fs::read(dir.join(another)).unwrap(), [1, 2]);
        assert_eq!(fs::read(dir.join(&path)).unwrap(), [0, 255, 1]);
        assert!(
            open(&dir, true)
                .save_copy_bytes(&path, bytes.to_vec())
                .is_err()
        );
    }
    assert!(vault.save_copy_bytes("../other.png", vec![]).is_err());
    assert_eq!(
        datalith_mobile::text(TextKey::ExportBeforeRemoval),
        "This vault has private drafts or copies. Export them before removing it from Recents."
    );
    fs::remove_dir_all(dir).unwrap();
}

fn check_note_priority() {
    use datalith_vault::{CatalogState, VaultCatalog};
    for suffix in ["png", "base", "todotxt"] {
        let dir = scratch(&format!("note-priority-{suffix}"));
        let other = format!("Paris.{suffix}");
        for file in ["Paris.md", &other] {
            fs::write(dir.join(file), "").unwrap();
        }
        let links = dir.join("Links.md");
        fs::write(&links, "[[Paris]]").unwrap();
        let desktop =
            VaultCatalog::open(&dir, datalith_core::file_types::registered_file_types()).unwrap();
        let start = std::time::Instant::now();
        while desktop.state() == CatalogState::Syncing {
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let resolved = desktop.resolve("Paris").unwrap();
        assert_eq!(resolved, dir.join("Paris.md"));
        let files = ["Paris.md".to_string(), other.clone()];
        let mobile = datalith_mobile::link_path(&files, "Links.md", "Paris");
        assert_eq!(mobile.as_deref().map(|p| dir.join(p)), Some(resolved));
        assert_eq!(
            datalith_mobile::link_path(&files, "Links.md", &other),
            Some(other)
        );
        drop(desktop);
        let catalog = Arc::new(open(&dir, false))
            .open_catalog(&dir.to_string_lossy())
            .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        check_local_link(&catalog, "Links.md", "Paris", "Paris.md");
        let accepted = catalog
            .accept_link("Links.md", "[[Par".into(), 5, "Paris.md")
            .unwrap();
        assert_eq!(accepted.source, "[[Paris]]");
        let moved = catalog.rename_item("Paris.md", "Lyon").unwrap();
        assert_eq!(moved.updated, ["Links.md"]);
        assert_eq!(moved.failed, Vec::<String>::new());
        assert_eq!(fs::read_to_string(&links).unwrap(), "[[Lyon]]");
        drop(catalog);
        fs::remove_dir_all(dir).unwrap();
    }
}

fn check_saved_during_another_scan(data: &Path) {
    let dir = scratch("busy-save");
    let id = "busy-save";
    fs::write(dir.join("Note.md"), "before").unwrap();
    let vault = Arc::new(open(&dir, false));
    let catalog = vault.clone().open_catalog(id).unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let lock = fs::File::open(provider_cache(data, id).join("scan.lock")).unwrap();
    lock.try_lock().unwrap();
    vault
        .save("Note.md".into(), "before".into(), "orchard")
        .unwrap();
    drop(lock);
    let start = std::time::Instant::now();
    while catalog.state() != IndexState::Ready && start.elapsed().as_secs() < 8 {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert_eq!(catalog.state(), IndexState::Ready);
    assert!(!catalog.search("orchard", None).unwrap().is_empty());
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_concurrent_reopen(data: &Path) {
    check_reuse_when_opening();
    check_progressive_scan();
    check_search_limits();
    check_links_while_loading();
    check_image_names(data);
    check_interrupted_batch(data);
    check_saved_during_another_scan(data);
    let dir = scratch("concurrent-reopen");
    let id = "concurrent-reopen";
    fs::write(dir.join("Note.md"), "ready").unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let probe = Arc::new(ReadProbe::default());
    *probe.hold.lock().unwrap() = Some(barrier.clone());
    let first = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe),
            ..Directory::default()
        }),
        false,
    ))
    .open_catalog(id)
    .unwrap();
    barrier.wait();
    let second = Arc::new(open(&dir, false)).open_catalog(id).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    barrier.wait();
    assert_eq!(wait(&first), IndexState::Ready);
    assert_eq!(wait(&second), IndexState::Ready);
    let lock = fs::File::open(provider_cache(data, id).join("scan.lock")).unwrap();
    lock.try_lock().unwrap();
    let now = std::time::Instant::now();
    assert!(matches!(second.refresh(), Err(VaultError::CacheBusy)));
    assert!((3..10).contains(&now.elapsed().as_secs()));
    assert!(second.cache_busy());
    assert!(matches!(
        second.search("ready", None),
        Err(VaultError::CacheBusy)
    ));
    assert!(matches!(
        second.rename_item("Note.md", "Later"),
        Err(VaultError::CacheBusy)
    ));
    drop(lock);
    second.refresh().unwrap();
    assert!(!second.cache_busy());
    assert_eq!(wait(&second), IndexState::Ready);
    drop(first);
    drop(second);
    fs::remove_dir_all(dir).unwrap();
}

fn check_deleted_backlink() {
    let dir = scratch("deleted-backlink");
    fs::write(dir.join("Old.md"), "original").unwrap();
    let links = dir.join("Links.md");
    fs::write(&links, "[[Old]]").unwrap();
    let reopen = || {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                lost_reply: true.into(),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog("deleted-backlink")
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    let catalog = reopen();
    assert!(catalog.rename_item("Old.md", "lost").is_err());
    let pending = catalog.pending_relocation().unwrap();
    assert_eq!(pending, ["Old.md", "lost.md", "Links.md"]);
    fs::remove_file(links).unwrap();
    assert!(catalog.acknowledge_relocation(&pending).unwrap());
    drop(catalog);
    assert_eq!(reopen().pending_relocation().unwrap(), Vec::<String>::new());
    fs::remove_dir_all(dir).unwrap();
}

fn check_folder_board() {
    let dir = scratch("folder-board");
    let old = dir.join("Old");
    fs::create_dir(&old).unwrap();
    let folder = dir.join("Books");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("B.md"), "body").unwrap();
    fs::write(old.join("A.md"), "source [[Old/A]]").unwrap();
    fs::write(dir.join("Links.md"), "[[Old/A]]").unwrap();
    fs::write(dir.join("Unreadable.md"), [255]).unwrap();
    let catalog = Arc::new(open(&dir, false))
        .open_catalog(&dir.to_string_lossy())
        .unwrap();
    let request = base(
        &catalog,
        "views: [{type: kanban, name: Folder, groupBy: {property: file.folder}}]",
        None,
        BaseState::Ready,
    );
    let col = (0..request.info().unwrap().group_count)
        .find(|i| request.board_column(*i).unwrap().folder.as_deref() == Some("Books"))
        .unwrap();
    let row = request
        .rows(0, 100)
        .into_iter()
        .find(|r| r.path == "Old/A.md")
        .unwrap()
        .index;
    assert!(request.move_card_error(row, col).is_none());
    let edit = request
        .move_card(row, col, "source [[Old/A]]".into())
        .unwrap();
    assert!(edit.relocation().is_none());
    fs::write(folder.join("A.md"), "other").unwrap();
    assert!(matches!(edit.save(), Err(VaultError::Conflict)));
    fs::remove_file(folder.join("A.md")).unwrap();
    fs::write(old.join("A.md"), "different").unwrap();
    assert!(matches!(edit.save(), Err(VaultError::Conflict)));
    fs::write(old.join("A.md"), "source [[Old/A]]").unwrap();
    edit.save().unwrap();
    let report = edit.relocation().unwrap();
    assert_eq!(report.path, "Books/A.md");
    assert_eq!(edit.source(), "source [[Books/A]]");
    assert_eq!(report.failed, ["Unreadable.md"]);
    assert_eq!(report.updated, ["Books/A.md", "Links.md"]);
    assert_eq!(
        fs::read_to_string(dir.join("Links.md")).unwrap(),
        "[[Books/A]]"
    );
    fs::write(old.join("A.md"), "external").unwrap();
    assert!(matches!(edit.undo(), Err(VaultError::Conflict)));
    assert_eq!(fs::read_to_string(old.join("A.md")).unwrap(), "external");
    fs::remove_file(old.join("A.md")).unwrap();
    fs::write(folder.join("A.md"), "different").unwrap();
    assert!(matches!(edit.undo(), Err(VaultError::Conflict)));
    fs::write(folder.join("A.md"), "source [[Books/A]]").unwrap();
    edit.undo().unwrap();
    assert_eq!(edit.path(), "Old/A.md");
    assert_eq!(
        fs::read_to_string(old.join("A.md")).unwrap(),
        "source [[Old/A]]"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Links.md")).unwrap(),
        "[[Old/A]]"
    );
    drop(request);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_outline(catalog: &MobileCatalog) {
    use datalith_mobile::current_heading;
    let source = "---\r\nname: title\r\n---\r\n🌲\r\n\r\n# **One** [[Notes|Alias]]\r\n\r\n~~~\r\n# hidden\r\n~~~\r\n\r\n## Two `code`\r\n\r\nTwo\r\n---\r\n";
    let doc = catalog.reader("From.md", source);
    let at =
        |s: &str| u32::try_from(source.split_once(s).unwrap().0.encode_utf16().count()).unwrap();
    let headings = &doc.headings;
    assert_eq!(
        headings
            .iter()
            .map(|h| (h.level, h.text.as_str(), h.position))
            .collect::<Vec<_>>(),
        [
            (1, "One Alias", at("# **One")),
            (2, "Two code", at("## Two")),
            (2, "Two", at("Two\r\n---"))
        ]
    );
    assert_eq!(current_heading(headings, 0), None);
    assert_eq!(current_heading(headings, at("# hidden")), Some(0));
    assert_eq!(current_heading(headings, at("## Two")), Some(1));
    assert_eq!(current_heading(headings, u32::MAX), Some(2));
    assert_eq!(current_heading(&[], 42), None);
}
fn check_graph(catalog: &Arc<MobileCatalog>, source: &str) {
    let request = catalog
        .clone()
        .graph_view(source.into(), Some("Network".into()));
    let start = std::time::Instant::now();
    while request.state() == BaseState::Loading {
        assert!(start.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(request.state(), BaseState::Ready, "{:?}", request.issue());
    let graph = request.graph().unwrap();
    let model = graph.model();
    assert_eq!(model.nodes.len(), 2);
    assert!(model.nodes.iter().any(|n| n.path == "A.md"));
    assert!(!graph.move_node(0, f32::NAN, 0.));
    assert!(!graph.move_node(2, 0., 0.));
    for _ in 0..100 {
        if graph.advance(4000, None).settled {
            break;
        }
    }
    let rest = graph.advance(0, None);
    assert!(rest.settled);
    assert_eq!(graph.advance(2000, None).positions, rest.positions);
    assert!(graph.move_node(0, 1234., 345.));
    assert_eq!(graph.hit_test(1234., 345.), Some(0));
    let frame = graph.advance(100, Some(0));
    assert!(!frame.settled);
    assert!(frame.positions.starts_with(&1234_f32.to_le_bytes()));
    let c = graph.fit(360., 720.);
    assert!(graph.labels(c, 360., 720., Some(0)).contains(&0));
    request.cancel();
    assert!(request.graph().is_none());
}

#[test]
fn shared_notes_are_exclusive_and_keep_the_original_body() {
    use datalith_mobile::shared_note_title;
    let dir = scratch("incoming");
    let vault = open(&dir, false);
    fs::create_dir(dir.join("Inbox")).unwrap();
    fs::write(dir.join("Inbox/Test.md"), "original").unwrap();
    let url = "https://example.com/a?x=1&y=2";
    assert_eq!(
        vault.save_shared_note("Inbox", "Test", url).unwrap(),
        "Inbox/Test 1.md"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Inbox/Test.md")).unwrap(),
        "original"
    );
    assert_eq!(
        fs::read_to_string(dir.join("Inbox/Test 1.md")).unwrap(),
        format!("---\ntitle: \"Test\"\nsource: \"{url}\"\n---\n\n{url}")
    );
    let text = "---\r\nnot: metadata\r\n---\r\n🌲";
    let name = shared_note_title(" ../Bad\\Name: *? ", text);
    let path = vault.save_shared_note("", &name, text).unwrap();
    assert!(!path.contains('/'));
    assert!(fs::read_to_string(dir.join(path)).unwrap().ends_with(text));
    assert!(shared_note_title("", &"🌲".repeat(300)).len() <= 200);
    for title in ["", "..", "a/b", "a\\b", "bad\nname", ".hidden"] {
        assert!(vault.save_shared_note("", title, text).is_err());
    }
    for folder in ["../x", "/", "Gone", ".datalith", "Inbox/../other"] {
        assert!(vault.save_shared_note(folder, "Safe", text).is_err());
    }
    assert!(matches!(
        open(&dir, true).save_shared_note("", "Read only", text),
        Err(VaultError::ReadOnly)
    ));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn phone_backup() {
    use datalith_mobile::private_recovery_copies;
    if std::env::var_os("DATALITH_TEST_PHONE").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "phone_backup", "--nocapture"])
            .env("DATALITH_TEST_PHONE", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let data = scratch("phone");
    let dir = scratch("documents");
    let id = "unopened";
    let cache = provider_cache(&data, id);
    let key = cache.file_name().unwrap();
    let undo = data.join("mobile-undo").join(key);
    let recovery = data.join("mobile-recovery").join(key);
    check_legacy_backup(&data, id, &cache, &undo, &recovery);
    let reopen = || Arc::new(open(&dir, false)).open_catalog(id).unwrap();
    let catalog = reopen();
    assert_eq!(wait(&catalog), IndexState::Empty);
    assert_eq!(catalog.undo_options().unwrap().len(), 3);
    assert_eq!(catalog.undo_delete_by_id("first").unwrap(), "Undo.md");
    assert_eq!(fs::read(dir.join("Undo.md")).unwrap(), b"Undo.md");
    fs::write(dir.join("A.md"), "older").unwrap();
    fs::write(dir.join("B.md"), "newer").unwrap();
    catalog.delete_item("A.md").unwrap();
    catalog.delete_item("B.md").unwrap();
    fs::write(dir.join("B.md"), "occupied").unwrap();
    assert!(catalog.undo_delete().is_err());
    let copies = catalog.recovery_copies().unwrap();
    assert_eq!(copies.len(), 5);
    for copy in copies {
        let root = if matches!(copy.original_path.as_str(), "Keep.md" | "B.md") {
            &recovery
        } else {
            &undo
        };
        assert!(Path::new(&copy.backup_path).starts_with(root));
    }
    let failed = catalog
        .undo_options()
        .unwrap()
        .into_iter()
        .find(|o| o.path == "B.md")
        .unwrap();
    // Interrupted after recording failure and before moving the payload.
    let payload = recovery.join(&failed.id).join("B.md");
    fs::rename(
        &payload,
        undo.join(".datalith/recovery")
            .join(&failed.id)
            .join("B.md"),
    )
    .unwrap();
    fs::write(undo.join("failed"), &failed.id).unwrap();
    assert_eq!(private_recovery_copies(id).unwrap().len(), 5);
    assert_eq!(fs::read(payload).unwrap(), b"newer");
    fs::remove_file(dir.join("B.md")).unwrap();
    assert_eq!(catalog.undo_delete_by_id(&failed.id).unwrap(), "B.md");
    assert_eq!(fs::read(dir.join("B.md")).unwrap(), b"newer");
    assert!(!recovery.join(&failed.id).exists());
    catalog.delete_item("B.md").unwrap();
    fs::write(dir.join("B.md"), "occupied").unwrap();
    assert!(catalog.undo_delete().is_err());
    drop(catalog);
    fs::remove_dir_all(data.join("mobile-vaults")).unwrap();
    fs::remove_dir_all(data.join("mobile-undo")).unwrap();
    let copies = private_recovery_copies(id).unwrap();
    assert_eq!(copies.len(), 2);
    for copy in copies {
        let expected = if copy.original_path == "B.md" {
            "newer"
        } else {
            "Keep.md"
        };
        assert_eq!(fs::read_to_string(copy.backup_path).unwrap(), expected);
    }
    let catalog = reopen();
    assert_eq!(wait(&catalog), IndexState::Ready);
    assert_eq!(catalog.undo_paths().unwrap(), Vec::<String>::new());
    assert_eq!(catalog.recovery_copies().unwrap().len(), 2);
    assert_eq!(catalog.search("occupied", None).unwrap().len(), 1);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(data).unwrap();
}

fn check_legacy_backup(data: &Path, id: &str, cache: &Path, undo: &Path, recovery: &Path) {
    use datalith_mobile::private_recovery_copies;
    let old = cache.join(".datalith");
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    for (group, record, name) in [
        ("deleted", "first", "Undo.md"),
        ("recovery", "second", "Keep.md"),
        ("recovery", "third", "Expired.md"),
        ("recovery", "fourth", "Protected.md"),
    ] {
        let path = old.join(group).join(record);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(name), name).unwrap();
        fs::write(
            path.join(".manifest"),
            serde_json::to_vec(&(now, name, [(name, false)])).unwrap(),
        )
        .unwrap();
        if record == "third" {
            continue;
        }
        fs::write(
            path.join(".cursor"),
            if record == "second" {
                "[1,false,1,null]"
            } else {
                "[1,false,0,null]"
            },
        )
        .unwrap();
    }
    start(data.to_string_lossy().into_owned());
    assert!(recovery.join("second/Keep.md").is_file());
    assert!(!recovery.join("second/.cursor").exists());
    assert!(undo.join(".datalith/deleted/first/Undo.md").is_file());
    assert_eq!(private_recovery_copies(id).unwrap().len(), 4);

    // Interrupted after moving the payload but before moving its journal.
    fs::rename(undo.join(".datalith/recovery"), old.join("recovery")).unwrap();
    fs::copy(
        recovery.join("second/Keep.md"),
        old.join("recovery/second/Keep.md"),
    )
    .unwrap();
    // An earlier attempt also left an identical record on both sides.
    let duplicate = old.join("deleted/first");
    fs::create_dir_all(&duplicate).unwrap();
    for file in ["Undo.md", ".manifest", ".cursor"] {
        fs::copy(
            undo.join(".datalith/deleted/first").join(file),
            duplicate.join(file),
        )
        .unwrap();
    }
    let copies = private_recovery_copies(id).unwrap();
    assert_eq!(copies.len(), 4);
    for name in ["Expired.md", "Protected.md"] {
        let copy = copies.iter().find(|c| c.original_path == name).unwrap();
        assert!(Path::new(&copy.backup_path).starts_with(undo));
        assert_eq!(fs::read_to_string(&copy.backup_path).unwrap(), name);
    }
    assert_eq!(fs::read_dir(recovery).unwrap().count(), 1);
    assert!(!recovery.join("second/.manifest").exists());
    assert!(recovery.join("second/Keep.md").is_file());
}

fn check_links() {
    check_canonical_links();
    check_extensionless_links();
    check_note_priority();
    check_table_link_move();
}

fn check_table_link_move() {
    use datalith_mobile::{BlockContent, Destination};

    let dir = scratch("table-link-move");
    fs::create_dir(dir.join("France")).unwrap();
    fs::write(dir.join("France/Paris.md"), "target").unwrap();
    let links = dir.join("Links.md");
    let table = "| City |\n| --- |\n| [[Paris\\|Ma ville]] [[France/Paris\\|Ville]] |";
    fs::write(&links, table).unwrap();
    let catalog = Arc::new(open(&dir, false))
        .open_catalog("table-link-move")
        .unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let check = |expected: &str, path: &str| {
        let content = fs::read_to_string(&links).unwrap();
        assert_eq!(content, expected);
        let model = catalog.reader("Links.md", &content);
        let links = match &model.blocks.first().unwrap().content {
            BlockContent::Table { rows, .. } => rows
                .iter()
                .flatten()
                .flatten()
                .filter_map(|s| s.link.clone())
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        assert_eq!(links, vec![Destination::Local { path: path.into() }; 2]);
    };
    check(table, "France/Paris.md");
    let renamed = catalog.rename_item("France/Paris.md", "Lutèce").unwrap();
    assert_eq!(renamed.updated, ["Links.md"]);
    let renamed_table = table.replace("Paris", "Lutèce");
    check(&renamed_table, &renamed.path);
    let moved = catalog.move_item(&renamed.path, "").unwrap();
    assert_eq!(moved.updated, ["Links.md"]);
    check(&renamed_table.replace("France/", ""), "Lutèce.md");
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_missing_move() {
    let dir = scratch("missing-move");
    fs::write(dir.join("Old.md"), "original").unwrap();
    let links = dir.join("Links.md");
    fs::write(&links, "[[Old]]").unwrap();
    let reopen = |placeholder: Option<&str>| {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                lost_reply: true.into(),
                placeholder: placeholder.map(str::to_owned),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog("missing-move")
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    let catalog = reopen(None);
    assert!(catalog.rename_item("Old.md", "lost").is_err());
    drop(catalog);
    let catalog = reopen(Some("lost.md"));
    let pending = catalog.pending_relocation().unwrap();
    assert_eq!(pending, ["Old.md", "lost.md", "Links.md"]);
    assert!(!catalog.acknowledge_relocation(&pending).unwrap());
    assert_eq!(fs::read_to_string(&links).unwrap(), "[[Old]]");
    drop(catalog);
    fs::remove_file(dir.join("lost.md")).unwrap();

    let marker = dir.join(".unlisted");
    fs::write(&marker, "").unwrap();
    let catalog = reopen(None);
    assert!(!catalog.acknowledge_relocation(&pending).unwrap());
    drop(catalog);
    fs::remove_file(marker).unwrap();

    let placeholder = dir.join(".lost.md.icloud");
    fs::write(&placeholder, "").unwrap();
    let catalog = reopen(None);
    assert!(!catalog.acknowledge_relocation(&pending).unwrap());
    drop(catalog);
    fs::remove_file(placeholder).unwrap();

    let catalog = reopen(Some("Links.md"));
    assert!(!catalog.acknowledge_relocation(&pending).unwrap());
    drop(catalog);

    let catalog = reopen(None);
    assert_eq!(catalog.pending_relocation().unwrap(), pending);
    assert!(!catalog.acknowledge_relocation(&["stale".into()]).unwrap());
    assert!(catalog.acknowledge_relocation(&pending).unwrap());
    drop(catalog);
    assert_eq!(
        reopen(None).pending_relocation().unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(fs::read_to_string(links).unwrap(), "[[Old]]");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shared_files_preserve_bytes_and_never_replace_an_existing_item() {
    let dir = scratch("shared-files");
    let vault = open(&dir, false);
    fs::create_dir(dir.join("Inbox")).unwrap();
    let original = "🌲\r\nLast line  ";
    let path = vault
        .save_shared_file(
            "Inbox",
            "Trip",
            "Trip.txt",
            original.as_bytes().to_vec(),
            true,
            "",
        )
        .unwrap();
    assert!(
        fs::read_to_string(dir.join(&path))
            .unwrap()
            .ends_with(original)
    );
    fs::write(dir.join("Inbox/Trail.png"), b"keep").unwrap();
    let bytes = vec![0, 0xff, 5];
    let new = vault
        .save_shared_file("Inbox", "Trip", "Trail.png", bytes.clone(), false, "")
        .unwrap();
    assert_ne!(path, new);
    assert_eq!(fs::read(dir.join("Inbox/Trail.png")).unwrap(), b"keep");
    assert_eq!(fs::read(dir.join("Inbox/Trail 1.png")).unwrap(), bytes);
    assert!(
        fs::read_to_string(dir.join(new))
            .unwrap()
            .ends_with("![Trail 1.png](./Trail%201%2Epng)")
    );
    for (folder, title, name) in [
        ("../", "Trip", "a.txt"),
        ("Inbox", "bad/title", "a.png"),
        ("Inbox", "Trip", "../a.png"),
        ("gone", "Trip", "a.png"),
    ] {
        assert!(
            vault
                .save_shared_file(folder, title, name, bytes.clone(), false, "")
                .is_err()
        );
    }
    assert!(matches!(
        open(&dir, true).save_shared_file("", "Trip", "Trail.png", bytes, false, ""),
        Err(VaultError::ReadOnly)
    ));
    assert_eq!(fs::read_dir(dir.join("Inbox")).unwrap().count(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn streamed_share_proposes_a_safe_free_path_without_creating_it() {
    use datalith_mobile::{
        safe_shared_filename, shared_attachment_markdown, shared_file_limit_bytes,
    };
    let dir = scratch("streamed-share");
    let vault = open(&dir, false);
    fs::create_dir(dir.join("Inbox")).unwrap();
    fs::write(dir.join("Inbox/PHOTO 12-30.jpg"), b"keep").unwrap();
    assert_eq!(shared_file_limit_bytes(), 20_000_000);
    assert_eq!(safe_shared_filename("Photo 12:30.jpg"), "Photo 12-30.jpg");
    let long = safe_shared_filename(&format!("{}.jpg", "🌲".repeat(100)));
    assert_eq!(long, format!("{}.jpg", "🌲".repeat(59)));
    assert_eq!(
        vault
            .available_shared_path("Inbox", "Photo 12:30.jpg")
            .unwrap(),
        "Inbox/Photo 12-30 1.jpg"
    );
    assert_eq!(
        shared_attachment_markdown("a [b].jpg"),
        r"![a \[b\].jpg](./a%20%5Bb%5D%2Ejpg)"
    );
    assert_eq!(shared_attachment_markdown("a.pdf"), "[a.pdf](./a%2Epdf)");
    for (folder, file) in [
        ("../", "a"),
        ("Gone", "a"),
        ("", "../photo"),
        (".datalith", "a"),
    ] {
        assert!(vault.available_shared_path(folder, file).is_err());
    }
    assert!(matches!(
        open(&dir, true).available_shared_path("", "photo"),
        Err(VaultError::ReadOnly)
    ));
    assert_eq!(fs::read_dir(dir.join("Inbox")).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shared_documents_keep_properties_and_task_syntax() {
    let dir = scratch("shared-documents");
    let vault = open(&dir, false);
    for (name, title, expected, body) in [
        (
            "Old.md",
            "New",
            "New.md",
            "---\r\ntitle: Mine\r\ntags: [a, b]\r\n---\r\nBody  ",
        ),
        (
            "List.todotxt",
            "Trip",
            "Trip.todotxt",
            "(A) Map +trip\nx 2026-01-01 Boots\n",
        ),
    ] {
        let path = vault
            .save_shared_file("", title, name, body.as_bytes().to_vec(), true, "")
            .unwrap();
        assert_eq!(path, expected);
        assert_eq!(fs::read(dir.join(path)).unwrap(), body.as_bytes());
    }
    assert_eq!(
        datalith_mobile::shared_note_title("", "https://www.example.org/a/b?q=1"),
        "example.org"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shared_attachment_survives_note_failure_without_duplicates_on_retry() {
    let dir = scratch("share-retry");
    let vault = MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            offline: Some("Trip.md".into()),
            ..Directory::default()
        }),
        false,
    );
    fs::write(dir.join("Photo 12-30.jpg"), b"keep").unwrap();
    let share = |title| {
        vault.save_shared_file(
            "",
            title,
            "Photo 12:30.jpg",
            vec![1, 2, 3],
            false,
            "Across the lake",
        )
    };
    assert!(share("Trip").is_err());
    let note = share("Retry").unwrap();
    assert_eq!(fs::read(dir.join("Photo 12-30.jpg")).unwrap(), b"keep");
    assert_eq!(fs::read(dir.join("Photo 12-30 1.jpg")).unwrap(), [1, 2, 3]);
    assert!(!dir.join("Photo 12-30 2.jpg").exists());
    assert!(
        fs::read_to_string(dir.join(&note))
            .unwrap()
            .ends_with("\n\nAcross the lake")
    );
    assert!(
        fs::read_to_string(dir.join(note))
            .unwrap()
            .contains("Photo 12-30 1.jpg")
    );
    fs::remove_dir_all(dir).unwrap();
}

fn check_links_while_loading() {
    use datalith_mobile::{BlockContent, Destination};
    let root = scratch("live-links");
    fs::write(root.join("Home.md"), "[[Garden]]").unwrap();
    fs::write(root.join("Old.md"), "leaves").unwrap();
    let probe = Arc::new(ReadProbe::default());
    let barrier = Arc::new(std::sync::Barrier::new(2));
    *probe.hold.lock().unwrap() = Some(barrier.clone());
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: root.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("live-links").unwrap();
    let resolve = |target: &str| {
        let model = catalog.reader("Home.md", &format!("[[{target}]]"));
        match &model.blocks.first().unwrap().content {
            BlockContent::Paragraph { spans } => spans.first().and_then(|span| span.link.clone()),
            _ => None,
        }
    };
    barrier.wait();
    let created = vault.create_item("", TextKey::NewNote, "Garden").unwrap();
    let during_read = resolve("Garden");
    barrier.wait();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let renamed = catalog.rename_item("Old.md", "Forest").unwrap();
    *probe.list_hold.lock().unwrap() = Some(barrier.clone());
    let other = catalog.clone();
    let refresh = std::thread::spawn(move || other.refresh());
    barrier.wait();
    let during_list = (resolve("Forest"), resolve("Old"));
    barrier.wait();
    refresh.join().unwrap().unwrap();
    assert_eq!(
        (during_read, during_list),
        (
            Some(Destination::Local { path: created }),
            (
                Some(Destination::Local { path: renamed.path }),
                Some(Destination::Missing {
                    target: "Old".into()
                })
            )
        )
    );
    fs::remove_dir_all(root).unwrap();
}

fn check_search_limits() {
    let limits = datalith_mobile::search_limits();
    assert_eq!(limits.choices, [10, 25, 50, 100]);
    assert_eq!(limits.default_limit, 25);
    let dir = scratch("search-limits");
    for i in 0..120 {
        fs::write(dir.join(format!("{i}.md")), "orchardmarker").unwrap();
    }
    let probe = Arc::new(ReadProbe::default());
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog("search-limits").unwrap();
    assert_eq!(wait(&catalog), IndexState::Ready);
    let query = "orchardmarker";
    let all = catalog.search(query, Some(100)).unwrap();
    assert_eq!(all.len(), 100);
    assert_eq!(catalog.search(query, None).unwrap().len(), 25);
    for (limit, expected) in [
        (10, 10),
        (25, 25),
        (50, 50),
        (100, 100),
        (-1, 25),
        (101, 25),
    ] {
        assert_eq!(catalog.search(query, Some(limit)).unwrap().len(), expected);
    }
    let barrier = Arc::new(std::sync::Barrier::new(2));
    *probe.list_hold.lock().unwrap() = Some(barrier.clone());
    let other = catalog.clone();
    let refresh = std::thread::spawn(move || other.refresh());
    barrier.wait();
    for hit in all.iter().take(12) {
        vault
            .save(hit.item.path.clone(), query.into(), "changed")
            .unwrap();
    }
    let partial = catalog.search_available(query, Some(10));
    let default = catalog.search_available(query, None);
    let maximum = catalog.search_available(query, Some(100));
    let invalid = catalog.search_available(query, Some(0));
    barrier.wait();
    refresh.join().unwrap().unwrap();
    assert_eq!(default.unwrap().len(), 25);
    assert_eq!(invalid.unwrap().len(), 25);
    assert_eq!(maximum.unwrap().len(), 100);
    assert_eq!(
        partial
            .unwrap()
            .iter()
            .map(|h| &h.item.path)
            .collect::<Vec<_>>(),
        all.iter()
            .skip(12)
            .take(10)
            .map(|h| &h.item.path)
            .collect::<Vec<_>>()
    );
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_progressive_scan() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = scratch("progressive");
    for i in 0..256 {
        fs::write(dir.join(format!("Note{i:03}.md")), "garden").unwrap();
    }
    fs::write(dir.join("Active.md"), "orchardmarker").unwrap();
    fs::write(dir.join("Recent.md"), "cherrymarker").unwrap();
    fs::write(dir.join("Cloud.md"), "offline").unwrap();
    let probe = Arc::new(ReadProbe::default());
    let reads = Arc::default();
    let open = || {
        Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                probe: Some(probe.clone()),
                revisions: true,
                reads: Arc::clone(&reads),
                placeholder: Some("Cloud.md".into()),
                ..Directory::default()
            }),
            false,
        ))
    };
    let vault = open();
    let catalog = vault
        .clone()
        .open_prioritized("progressive", vec!["Active.md".into(), "Recent.md".into()])
        .unwrap();
    let start = std::time::Instant::now();
    while catalog.search_revision() == 0 {
        assert!(start.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(catalog.state(), IndexState::Loading);
    assert_eq!(
        catalog
            .search_available("orchardmarker", None)
            .unwrap()
            .first()
            .unwrap()
            .item
            .path,
        "Active.md"
    );
    assert_eq!(
        catalog
            .search_available("cherrymarker", None)
            .unwrap()
            .first()
            .unwrap()
            .item
            .path,
        "Recent.md"
    );
    assert!(catalog.search("orchardmarker", None).is_err());
    assert!(!catalog.awaiting_listing());
    let note = catalog.reader("Recent.md", "[[Active]]");
    assert!(matches!(&note.blocks.first().unwrap().content,
    datalith_mobile::BlockContent::Paragraph { spans } if spans.iter().any(|s| {
        matches!(&s.link, Some(datalith_mobile::Destination::Local { path }) if path == "Active.md")
    })));
    assert!(matches!(
        catalog.move_item("Recent.md", ""),
        Err(VaultError::Indexing)
    ));
    let names = datalith_mobile::search_names(&catalog.scan_tree().unwrap(), "cloud");
    assert_eq!(names.first().unwrap().path, "Cloud.md");
    vault
        .save("Active.md".into(), "orchardmarker".into(), "pinemarker")
        .unwrap();
    assert!(
        catalog
            .search_available("orchardmarker", None)
            .unwrap()
            .is_empty()
    );
    catalog.cancel_scan();
    drop(catalog);
    let next = open().open_catalog("progressive").unwrap();
    assert_eq!(wait(&next), IndexState::Ready);
    assert_eq!(next.search("pinemarker", None).unwrap().len(), 1);
    assert!(next.search("orchardmarker", None).unwrap().is_empty());
    let paths = probe.paths.lock().unwrap();
    assert_eq!(paths.iter().filter(|p| *p == "Recent.md").count(), 1);
    assert!(!paths.iter().any(|p| p == "Cloud.md"));
    assert!(reads.load(Relaxed) < 300);
    assert_eq!(next.cached_tree().len(), 259);
    drop(paths);
    drop(next);
    fs::remove_dir_all(dir).unwrap();
}

fn check_image_names(data: &Path) {
    let dir = scratch("image-names");
    let id = "image-names";
    let probe = Arc::new(ReadProbe::default());
    let open = || {
        let catalog = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                revisions: true,
                probe: Some(probe.clone()),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog(id)
        .unwrap();
        assert_eq!(wait(&catalog), IndexState::Ready);
        catalog
    };
    fs::write(dir.join("Marine.md"), "Le corail").unwrap();
    let mut image = fs::File::create(dir.join("Corail.png")).unwrap();
    image.write_all(&[0xff]).unwrap();
    image.set_len(64 * 1024 * 1024).unwrap();
    drop(image);
    let catalog = open();
    let hits = catalog.search("Corail", None).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(
        hits.iter()
            .any(|hit| hit.item.path == "Corail.png" && hit.snippet.is_empty())
    );
    drop(catalog);
    let versions = provider_cache(data, id).join("versions.json");
    let (_, stamp, files): (u8, u64, serde_json::Value) =
        serde_json::from_slice(&fs::read(&versions).unwrap()).unwrap();
    fs::write(&versions, serde_json::to_vec(&(4, stamp, files)).unwrap()).unwrap();
    let catalog = open();
    assert_eq!(catalog.search("Corail", None).unwrap().len(), 2);
    fs::rename(dir.join("Corail.png"), dir.join("Lagune.png")).unwrap();
    catalog.refresh().unwrap();
    assert_eq!(catalog.search("Corail", None).unwrap().len(), 1);
    assert_eq!(catalog.search("Lagune", None).unwrap().len(), 1);
    fs::remove_file(dir.join("Lagune.png")).unwrap();
    catalog.refresh().unwrap();
    assert!(catalog.search("Lagune", None).unwrap().is_empty());
    assert_eq!(*probe.paths.lock().unwrap(), ["Marine.md"]);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}

fn check_interrupted_batch(data: &Path) {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = scratch("interrupted-batch");
    let id = "interrupted-batch";
    let cache = provider_cache(data, id);
    let versions = cache.join("versions.json");
    let marker = cache.join("versions.pending");
    let search = cache.join(".datalith/search_index");
    let reads = Arc::default();
    let open = || {
        let c = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                revisions: true,
                reads: Arc::clone(&reads),
                ..Directory::default()
            }),
            false,
        ))
        .open_catalog(id)
        .unwrap();
        assert_eq!(wait(&c), IndexState::Ready);
        c
    };
    fs::write(dir.join("Stable.md"), "forest").unwrap();
    fs::write(dir.join("Edit.md"), "old").unwrap();
    drop(open());
    for (stage, word) in ["intent", "database", "index", "checkpoint"]
        .into_iter()
        .zip(["peach", "lemon", "plum", "grape"])
    {
        let old = fs::read(&versions).unwrap();
        let (_, stamp, _): (u8, u64, serde_json::Value) = serde_json::from_slice(&old).unwrap();
        // Recreate each durable boundary from real, closed stores.
        let saved = cache.join("old-index");
        if stage == "database" {
            fs::create_dir(&saved).unwrap();
            for entry in fs::read_dir(&search).unwrap() {
                let item = entry.unwrap();
                fs::copy(item.path(), saved.join(item.file_name())).unwrap();
            }
        }
        fs::write(dir.join("Edit.md"), word).unwrap();
        if stage != "intent" {
            drop(open());
        }
        if stage == "database" {
            fs::remove_dir_all(&search).unwrap();
            fs::rename(saved, &search).unwrap();
        }
        if stage != "checkpoint" {
            fs::write(&versions, &old).unwrap();
        }
        fs::write(&marker, serde_json::to_vec(&(stamp, ["Edit.md"])).unwrap()).unwrap();
        reads.store(0, Relaxed);
        let c = open();
        assert_eq!(
            reads.load(Relaxed),
            usize::from(stage != "checkpoint"),
            "{stage}"
        );
        assert_eq!(c.search(word, None).unwrap().len(), 1, "{stage}");
        assert_eq!(c.search("forest", None).unwrap().len(), 1);
        assert!(c.search("old", None).unwrap().is_empty());
    }
    fs::remove_dir_all(dir).unwrap();
}

fn check_reuse_when_opening() {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, UNIX_EPOCH};

    let dir = scratch("metadata-reuse");
    let path = dir.join("Trees.md");
    let set = |word, ns| {
        fs::write(&path, word).unwrap();
        fs::File::open(&path)
            .unwrap()
            .set_modified(
                UNIX_EPOCH
                    .checked_add(Duration::new(1_704_067_200, ns))
                    .unwrap(),
            )
            .unwrap();
    };
    let reads = Arc::default();
    let open = |weak, strong| {
        let v = Arc::new(MobileVault::new(
            Box::new(Directory {
                root: dir.clone(),
                probe: Some(Arc::new(ReadProbe {
                    weak,
                    ..ReadProbe::default()
                })),
                revisions: strong,
                reads: Arc::clone(&reads),
                ..Directory::default()
            }),
            false,
        ));
        let c = v.clone().open_catalog("metadata-reuse").unwrap();
        assert_eq!(wait(&c), IndexState::Ready);
        (v, c)
    };
    set("pear", 100);
    drop(open(true, false));
    reads.store(0, Relaxed);
    set("plum", 100);
    let (vault, catalog) = open(true, false);
    assert_eq!(reads.load(Relaxed), 0);
    assert_eq!(catalog.verification_remaining().remaining, 0);
    assert_eq!(catalog.search("pear", None).unwrap().len(), 1);
    assert_eq!(vault.read_text("Trees.md".into()).unwrap(), "plum");
    assert_eq!(catalog.search("plum", None).unwrap().len(), 1);
    assert!(catalog.search("pear", None).unwrap().is_empty());
    assert!(matches!(
        vault.save("Trees.md".into(), "pear".into(), "lost"),
        Err(VaultError::Conflict)
    ));
    drop(catalog);
    set("kiwi", 200);
    reads.store(0, Relaxed);
    let (_, catalog) = open(true, false);
    assert_eq!(reads.load(Relaxed), 1);
    assert_eq!(catalog.search("kiwi", None).unwrap().len(), 1);
    drop(catalog);
    drop(open(true, true));
    reads.store(0, Relaxed);
    drop(open(true, true));
    assert_eq!(reads.load(Relaxed), 0);
    set("lime", 200);
    let (_, catalog) = open(true, true);
    assert_eq!(reads.swap(0, Relaxed), 1);
    assert_eq!(catalog.search("lime", None).unwrap().len(), 1);
    drop(catalog);
    drop(open(false, false));
    drop(open(false, false));
    assert_eq!(reads.load(Relaxed), 2);
    fs::remove_dir_all(dir).unwrap();
}

fn check_operation_listings() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = scratch("listings");
    fs::create_dir(dir.join("Harbor")).unwrap();
    let probe = Arc::new(ReadProbe::default());
    let vault = Arc::new(MobileVault::new(
        Box::new(Directory {
            root: dir.clone(),
            probe: Some(probe.clone()),
            ..Directory::default()
        }),
        false,
    ));
    let catalog = vault.clone().open_catalog(&dir.to_string_lossy()).unwrap();
    assert_eq!(wait(&catalog), IndexState::Empty);
    let count = || probe.listings.swap(0, Relaxed);
    count();
    let note = vault.create_item("", TextKey::NewNote, "A").unwrap();
    let create = count();
    let renamed = catalog.rename_item(&note, "B").unwrap();
    let rename = count();
    let moved = catalog.move_item(&renamed.path, "Harbor").unwrap();
    let transfer = count();
    let id = catalog.delete_item(&moved.path).unwrap();
    let delete = count();
    assert_eq!(catalog.undo_delete_by_id(&id).unwrap(), "Harbor/B.md");
    let undo = count();
    assert_eq!(fs::read(dir.join("Harbor/B.md")).unwrap(), b"");
    let totals = [create, rename, transfer, delete, undo];
    eprintln!("full listings (create, rename, move, delete, undo) {totals:?}");
    assert_eq!(totals, [0; 5]);

    fs::create_dir(dir.join("Other")).unwrap();
    fs::write(dir.join("Other/b.md"), "external").unwrap();
    assert!(matches!(
        catalog.move_item("Harbor/B.md", "Other"),
        Err(VaultError::Conflict)
    ));
    assert_eq!(
        fs::read_to_string(dir.join("Other/b.md")).unwrap(),
        "external"
    );
    fs::create_dir(dir.join("Other/Nested")).unwrap();
    fs::write(dir.join("Other/Nested/Leaf.md"), "leaf").unwrap();
    let folder = catalog.move_item("Other", "Harbor").unwrap();
    assert_eq!(folder.path, "Harbor/Other");
    assert_eq!(
        fs::read_to_string(dir.join("Harbor/Other/Nested/Leaf.md")).unwrap(),
        "leaf"
    );
    assert_eq!(count(), 0);

    fs::write(dir.join("Source.md"), "[[Leaf]]").unwrap();
    catalog.refresh().unwrap();
    count();
    fs::create_dir(dir.join("Outside")).unwrap();
    fs::write(dir.join("Outside/Leaf.md"), "other").unwrap();
    let renamed = catalog
        .rename_item("Harbor/Other/Nested/Leaf.md", "Branch")
        .unwrap();
    assert_eq!(renamed.failed, ["Source.md"]);
    assert_eq!(
        fs::read_to_string(dir.join("Source.md")).unwrap(),
        "[[Leaf]]"
    );
    assert_eq!(count(), 1);
    drop(catalog);
    fs::remove_dir_all(dir).unwrap();
}
