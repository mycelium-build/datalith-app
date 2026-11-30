use super::*;
use std::sync::mpsc;
use std::time::Duration;

/// An opaque grant served by host callbacks, using ordinary files only on the provider side.
struct Folder(PathBuf);
impl DocumentProvider for Folder {
    fn list(&self, directory: String) -> Result<Vec<String>> {
        std::fs::read_dir(self.0.join(directory))
            .map_err(FfiError::from_error)?
            .map(|entry| {
                entry
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .map_err(FfiError::from_error)
            })
            .collect()
    }
    fn is_directory(&self, path: String) -> Result<bool> {
        std::fs::metadata(self.0.join(path))
            .map(|m| m.is_dir())
            .map_err(FfiError::from_error)
    }
    fn read(&self, path: String) -> Result<Vec<u8>> {
        std::fs::read(self.0.join(path)).map_err(FfiError::from_error)
    }
    fn attributes(&self, path: String) -> Result<Metadata> {
        let attr = source::attributes(&self.0.join(path)).map_err(FfiError::from_error)?;
        Ok(Metadata {
            size: attr.size,
            modified_ns: attr.modified_ns,
        })
    }
    fn save(&self, path: String, expected: Option<Vec<u8>>, content: Vec<u8>) -> Result<()> {
        source::save_version(&self.0.join(path), expected.as_deref(), &content)
            .map_err(FfiError::from_error)
    }
    fn mkdir(&self, path: String) -> Result<()> {
        source::create_dir(&self.0.join(path)).map_err(FfiError::from_error)
    }
    fn rename(&self, from: String, to: String) -> Result<()> {
        source::rename(&self.0.join(from), &self.0.join(to)).map_err(FfiError::from_error)
    }
}
struct Changes(mpsc::Sender<Vec<String>>);
impl ChangeListener for Changes {
    fn changed(&self, paths: Vec<String>, _: bool) {
        let _ = self.0.send(paths);
    }
}

#[test]
fn search_and_edit_sample_vault_over_host_callbacks() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault");
    for entry in std::fs::read_dir(sample).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
        }
    }
    let vault = Vault::open(
        "content://documents/tree/sample".into(),
        Box::new(Folder(dir.path().into())),
        name(cache.path()),
    )
    .unwrap();
    vault.catalog.wait_until_ready(Duration::from_secs(30));
    let found = vault.search("search");
    assert!(found.windows(2).all(|p| p[0].score >= p[1].score));
    assert!(
        found
            .iter()
            .any(|h| h.path == "Search.md" && !h.excerpt.is_empty() && !h.highlights.is_empty())
    );
    assert!(vault.search(" ab ").is_empty());
    assert_eq!(vault.resolve("Search").as_deref(), Some("Search.md"));
    let welcome = vault.read("Welcome.md").unwrap();
    assert!(
        vault
            .render_markdown(&welcome)
            .iter()
            .flat_map(|b| &b.spans)
            .any(|s| s.wiki_target.as_deref() == Some("Search") && s.resolved)
    );
    assert!(
        vault
            .suggest_wiki_links("Sear", "Welcome.md")
            .iter()
            .any(|s| s == "Search")
    );
    // Restoring a note must also restore its rank, even with an existing SAF index.
    let modified = format!("{welcome}\nsearch search search");
    vault.write("Welcome.md", &welcome, &modified).unwrap();
    vault.write("Welcome.md", &modified, &welcome).unwrap();
    let scores = |hits: Vec<Hit>| {
        hits.into_iter()
            .map(|h| (h.path, h.score))
            .collect::<Vec<_>>()
    };
    assert_eq!(scores(vault.search("search")), scores(found));
    let (tx, rx) = mpsc::channel();
    vault.events(Box::new(Changes(tx))).unwrap();
    vault.create_folder("Notes").unwrap();
    vault.create_note("Notes/New.md").unwrap();
    vault.write("Notes/New.md", "", "observatory").unwrap();
    assert_eq!(vault.read("Notes/New.md").unwrap(), "observatory");
    assert!(vault.write("Notes/New.md", "", "stale edit").is_err());
    vault.create_note("Notes/A # B.md").unwrap();
    assert_eq!(
        vault
            .resolve_href("Notes/New.md", "./A%20%23%20B.md#heading")
            .unwrap()
            .as_deref(),
        Some("Notes/A # B.md")
    );
    assert!(
        vault
            .resolve_href("Notes/New.md", "../../outside.md")
            .is_err()
    );
    assert_eq!(
        vault
            .resolve_href("Notes/New.md", "https://example.org/a%20b")
            .unwrap(),
        None
    );
    assert!(
        vault
            .tree("Notes")
            .unwrap()
            .iter()
            .any(|entry| entry.path == "Notes/New.md")
    );
    assert!(
        vault
            .search("observatory")
            .iter()
            .any(|h| h.path == "Notes/New.md")
    );
    assert!(
        rx.recv_timeout(Duration::from_secs(5))
            .unwrap()
            .contains(&"Notes/New.md".to_string())
    );
    let tour = vault.read("Tour.todotxt").unwrap();
    let added = todo::edit_todo(
        &tour,
        None,
        todo::TodoEdit::Add {
            text: "androidtourfixture".into(),
        },
    )
    .unwrap();
    vault.write("Tour.todotxt", &tour, &added.text).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Tour.todotxt")).unwrap(),
        added.text
    );
    assert!(
        vault
            .search("androidtourfixture")
            .iter()
            .any(|h| h.path == "Tour.todotxt")
    );
    let docs = Vault::documentation(name(cache.path())).unwrap();
    assert!(docs.write("Tour.todotxt", &tour, &added.text).is_err());
    assert_eq!(docs.read("Tour.todotxt").unwrap(), tour);
}
