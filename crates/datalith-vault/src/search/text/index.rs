use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use conv::{ConvUtil, UnwrapOrSaturate};
use tantivy::{
    DocAddress, Index, IndexWriter, TantivyDocument, Term,
    directory::{Directory, META_LOCK, MmapDirectory},
    doc,
    schema::{Field, STORED, STRING, Schema, TEXT, Value},
};

use crate::path::display_name;
use crate::source;
use datalith_core::file_types::RegisteredFileTypes;

const INDEX_WRITER_BUDGET: usize = 50_000_000;

#[derive(Clone)]
pub struct Indexer {
    pub(crate) index: Index,
    pub(crate) path_field: Field,
    pub(crate) name_field: Field,
    pub(crate) content_field: Field,
    pub(crate) fingerprint_field: Field,
    file_types: RegisteredFileTypes,
}

fn writer(index: &Index) -> tantivy::Result<IndexWriter<TantivyDocument>> {
    use std::time::{Duration, Instant};
    use tantivy::{TantivyError, directory::error::LockError};
    let start = Instant::now();
    loop {
        match index.writer(INDEX_WRITER_BUDGET) {
            Err(TantivyError::LockFailure(LockError::LockBusy, _))
                if start.elapsed() < Duration::from_secs(30) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

fn is_delete_bitmap(path: &Path) -> bool {
    let Some((segment, stamp)) = path
        .to_str()
        .and_then(|name| name.strip_suffix(".del")?.split_once('.'))
    else {
        return false;
    };
    tantivy::index::SegmentId::from_uuid_string(segment).is_ok() && stamp.parse::<u64>().is_ok()
}

fn write_index(
    index: &Index,
    mut update: impl FnMut(&mut IndexWriter<TantivyDocument>) -> tantivy::Result<()>,
) -> tantivy::Result<()> {
    use tantivy::{TantivyError, directory::error::OpenWriteError};

    match update(&mut writer(index)?) {
        Err(TantivyError::OpenWriteError(OpenWriteError::FileAlreadyExists(path)))
            if is_delete_bitmap(&path) => {}
        result => return result,
    }
    // A commit interrupted before meta.json was published can leave a bitmap
    // at the next opstamp. Collect only unreferenced files under the writer lock.
    let mut fresh = writer(index)?;
    fresh.garbage_collect_files().wait()?;
    update(&mut fresh)
}

impl Indexer {
    pub(crate) fn apply(&self, removed: &[PathBuf], changed: &[PathBuf]) -> tantivy::Result<()> {
        self.apply_snapshot(removed, changed, None)
    }

    pub(crate) fn apply_snapshot(
        &self,
        removed: &[PathBuf],
        changed: &[PathBuf],
        snapshot: Option<&source::Snapshot>,
    ) -> tantivy::Result<()> {
        write_index(&self.index, |writer| {
            for path in removed.iter().chain(changed) {
                writer.delete_term(Term::from_field_text(
                    self.path_field,
                    &path.to_string_lossy(),
                ));
            }
            let files = changed
                .iter()
                .filter(|path| self.file_types.is_tracked(path))
                .filter_map(|path| {
                    fingerprint(path, snapshot, &self.file_types).map(|fp| (path.clone(), fp))
                })
                .collect();
            add_files(writer, &files, snapshot, self)?;
            writer.commit().map(|_| ())
        })
    }

    pub(crate) fn open_existing(root: &Path, file_types: RegisteredFileTypes) -> Result<Self> {
        let index_path = crate::environment::vault_dir(root)?.join("search_index");

        let mut schema_builder = Schema::builder();
        let path_field = schema_builder.add_text_field("path", STRING | STORED);
        let name_field = schema_builder.add_text_field("name", TEXT | STORED);
        let content_field = schema_builder.add_text_field("content", TEXT | STORED);
        let fingerprint_field = schema_builder.add_text_field("fingerprint", STRING | STORED);
        let schema = schema_builder.build();

        fs::create_dir_all(&index_path)
            .with_context(|| format!("Failed to create index dir: {}", index_path.display()))?;
        let directory = MmapDirectory::open(&index_path)?;
        let index = if Index::exists(&directory)? {
            Index::open(directory).context("Failed to open existing index")?
        } else {
            // A crash can leave .managed.json without meta.json. Serialize creators
            // and let Tantivy check again in case another process published first.
            let _lock = directory.acquire_lock(&META_LOCK)?;
            Index::open_or_create(directory, schema).context("Failed to initialize index")?
        };

        Ok(Self {
            index,
            path_field,
            name_field,
            content_field,
            fingerprint_field,
            file_types,
        })
    }

    pub(crate) fn synchronize(
        &self,
        catalogued_paths: &[PathBuf],
        snapshot: Option<&source::Snapshot>,
    ) -> Result<()> {
        // Decide what to add only after any previous window has committed its index.
        write_index(&self.index, |writer| {
            let reader = self.index.reader()?;
            let num_docs = reader.searcher().num_docs();

            if snapshot.is_none() && num_docs == 0 && !catalogued_paths.is_empty() {
                let files = catalogued_paths
                    .iter()
                    .filter(|path| self.file_types.is_tracked(path) && source::is_file(path))
                    .cloned()
                    .collect::<Vec<_>>();
                index_files(
                    writer,
                    &files,
                    &self.file_types,
                    self.path_field,
                    self.name_field,
                    self.content_field,
                    self.fingerprint_field,
                )?;
                writer.commit().map(|_| ())
            } else {
                incremental_update(self, writer, catalogued_paths, snapshot)
            }
        })?;
        Ok(())
    }
}

fn file_fingerprint(path: &Path, file_types: &RegisteredFileTypes) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    if !searches_text(path, file_types) {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    if source::is_read_only(path) {
        if let Ok(contents) = source::read(path) {
            contents.as_ref().hash(&mut hasher);
        }
    } else if let Ok(meta) = fs::metadata(path) {
        meta.len().hash(&mut hasher);
        if let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH)
        {
            dur.as_secs().hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn searches_text(path: &Path, file_types: &RegisteredFileTypes) -> bool {
    file_types
        .capabilities(path)
        .is_some_and(|capabilities| capabilities.text_search)
}

fn content(
    path: &Path,
    file_types: &RegisteredFileTypes,
    snapshot: Option<&source::Snapshot>,
) -> String {
    if !searches_text(path, file_types) {
        return String::new();
    }
    snapshot.map_or_else(
        || source::read_to_string(path).unwrap_or_default(),
        |files| {
            files
                .get(path)
                .and_then(|file| file.body.clone())
                .unwrap_or_default()
        },
    )
}

pub fn index_files(
    writer: &IndexWriter,
    paths: &[PathBuf],
    file_types: &RegisteredFileTypes,
    path_field: Field,
    name_field: Field,
    content_field: Field,
    fingerprint_field: Field,
) -> tantivy::Result<()> {
    for path in paths {
        let name = display_name(path);
        let content = content(path, file_types, None);
        let fp = file_fingerprint(path, file_types);
        writer.add_document(doc!(
            path_field => path.to_string_lossy().as_ref(),
            name_field => name,
            content_field => content.as_str(),
            fingerprint_field => fp.to_string(),
        ))?;
    }
    Ok(())
}

fn add_files(
    writer: &IndexWriter,
    files: &HashMap<PathBuf, u64>,
    snapshot: Option<&source::Snapshot>,
    indexer: &Indexer,
) -> tantivy::Result<()> {
    for (path, fp) in files {
        let name = display_name(path);
        let content = content(path, &indexer.file_types, snapshot);
        writer.add_document(doc!(
            indexer.path_field => path.to_string_lossy().as_ref(),
            indexer.name_field => name,
            indexer.content_field => content.as_str(),
            indexer.fingerprint_field => fp.to_string(),
        ))?;
    }
    Ok(())
}

fn fingerprint(
    path: &Path,
    snapshot: Option<&source::Snapshot>,
    file_types: &RegisteredFileTypes,
) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    if let Some(files) = snapshot {
        let file = files.get(path)?;
        if !searches_text(path, file_types) {
            return Some(0);
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        file.body.as_ref()?.as_bytes().hash(&mut hash);
        Some(hash.finish())
    } else {
        source::is_file(path).then(|| file_fingerprint(path, file_types))
    }
}

fn incremental_update(
    indexer: &Indexer,
    writer: &mut IndexWriter<TantivyDocument>,
    catalogued_paths: &[PathBuf],
    snapshot: Option<&source::Snapshot>,
) -> tantivy::Result<()> {
    let Indexer {
        ref index,
        path_field,
        fingerprint_field,
        ref file_types,
        ..
    } = *indexer;
    let reader = index.reader()?;
    let searcher = reader.searcher();

    let current: HashMap<PathBuf, u64> = catalogued_paths
        .iter()
        .filter(|path| file_types.is_tracked(path))
        .filter_map(|path| fingerprint(path, snapshot, file_types).map(|fp| (path.clone(), fp)))
        .collect();

    let mut indexed_paths: HashMap<PathBuf, u64> = HashMap::new();
    for (segment_ord, seg_reader) in searcher.segment_readers().iter().enumerate() {
        let segment_ord = segment_ord.approx_as::<u32>().unwrap_or_saturate();
        for doc_id in 0..seg_reader.max_doc() {
            if seg_reader.is_deleted(doc_id) {
                continue;
            }
            let addr = DocAddress::new(segment_ord, doc_id);
            let doc: TantivyDocument = match searcher.doc(addr) {
                Ok(d) => d,
                Err(_) => continue,
            };
            let path_str = doc.get_first(path_field).and_then(|v| v.as_str());
            let old_fp = doc
                .get_first(fingerprint_field)
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok());

            if let Some((path_str, old_fp)) = path_str.zip(old_fp) {
                indexed_paths.insert(PathBuf::from(path_str), old_fp);
            }
        }
    }

    for (path, old_fp) in &indexed_paths {
        match current.get(path) {
            Some(&new_fp) if new_fp == *old_fp => {}
            _ => {
                writer.delete_term(Term::from_field_text(path_field, &path.to_string_lossy()));
            }
        }
    }

    let changed_files: HashMap<PathBuf, u64> = current
        .into_iter()
        .filter(|(path, fingerprint)| indexed_paths.get(path) != Some(fingerprint))
        .collect();

    add_files(writer, &changed_files, snapshot, indexer)?;

    writer.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantivy::{collector::Count, query::TermQuery, schema::IndexRecordOption};

    fn replay_interrupted_commit(managed: bool) -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("index-replay-{:032x}", rand::random::<u128>()));
        fs::create_dir(&root)?;
        let paths = [root.join("first.md"), root.join("second.md")];
        fs::write(&paths[0], "plum")?;
        fs::write(&paths[1], "pear")?;
        let open =
            || Indexer::open_existing(&root, datalith_core::file_types::registered_file_types());
        let index = open()?;
        // Keep both notes in one segment so updating one requires a delete bitmap.
        let mut writer = index
            .index
            .writer_with_num_threads(1, INDEX_WRITER_BUDGET)?;
        index_files(
            &writer,
            &paths,
            &index.file_types,
            index.path_field,
            index.name_field,
            index.content_field,
            index.fingerprint_field,
        )?;
        writer.commit()?;
        drop(writer);
        let dir = crate::environment::vault_dir(&root)?.join("search_index");
        let meta = dir.join("meta.json");
        let manifest = dir.join(".managed.json");
        let previous = fs::read(&meta)?;
        let files = fs::read(&manifest)?;
        fs::write(&paths[0], "fresh kiwi")?;
        index.apply(&[], &paths[..1])?;
        drop(index);

        // Tantivy registers the bitmap before opening it, then publishes metadata last.
        anyhow::ensure!(fs::read_to_string(&manifest)?.contains(".del"));
        fs::write(meta, previous)?;
        if !managed {
            fs::write(manifest, files)?;
        }
        let index = open()?;
        let reader = index.index.reader()?;
        let old = reader.searcher();
        if managed {
            index.synchronize(&paths, None)?;
        } else {
            index.apply(&[], &paths[..1])?;
        }
        let count = |searcher: &tantivy::Searcher, word| {
            let term = Term::from_field_text(index.content_field, word);
            searcher.search(&TermQuery::new(term, IndexRecordOption::Basic), &Count)
        };
        anyhow::ensure!(count(&old, "plum")? == 1);
        reader.reload()?;
        let current = reader.searcher();
        anyhow::ensure!(count(&current, "plum")? == 0);
        anyhow::ensure!(count(&current, "kiwi")? == 1);
        anyhow::ensure!(count(&current, "pear")? == 1);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn full_disk_does_not_retry_a_bitmap_write() {
        use tantivy::{TantivyError, directory::error::OpenWriteError};

        let index = Index::create_in_ram(Schema::builder().build());
        let mut attempts = 0;
        let result = write_index(&index, |_| {
            attempts += 1;
            Err(OpenWriteError::wrap_io_error(
                std::io::ErrorKind::StorageFull.into(),
                format!(
                    "{}.6.del",
                    tantivy::index::SegmentId::generate_random().uuid_string()
                )
                .into(),
            )
            .into())
        });
        assert!(
            matches!(result, Err(TantivyError::OpenWriteError(OpenWriteError::IoError { io_error, .. }))
            if io_error.kind() == std::io::ErrorKind::StorageFull)
        );
        assert_eq!(attempts, 1);
    }

    #[test]
    fn interrupted_commit_with_managed_bitmap() -> Result<()> {
        replay_interrupted_commit(true)
    }

    #[test]
    fn interrupted_commit_with_unmanaged_bitmap() -> Result<()> {
        replay_interrupted_commit(false)
    }
}
