use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use conv::{ConvUtil, UnwrapOrSaturate};
use tantivy::{
    DocAddress, Index, IndexWriter, TantivyDocument, Term, doc,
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
        let mut writer = writer(&self.index)?;
        for path in removed.iter().chain(changed) {
            writer.delete_term(Term::from_field_text(
                self.path_field,
                &path.to_string_lossy(),
            ));
        }
        let files = changed
            .iter()
            .filter(|path| is_indexable(path, &self.file_types))
            .filter_map(|path| fingerprint(path, snapshot).map(|fp| (path.clone(), fp)))
            .collect();
        add_files(
            &writer,
            &files,
            snapshot,
            self.path_field,
            self.name_field,
            self.content_field,
            self.fingerprint_field,
        )?;
        writer.commit()?;
        Ok(())
    }

    pub(crate) fn open_existing(root: &Path, file_types: RegisteredFileTypes) -> Result<Self> {
        let index_path = crate::environment::vault_dir(root)?.join("search_index");

        let mut schema_builder = Schema::builder();
        let path_field = schema_builder.add_text_field("path", STRING | STORED);
        let name_field = schema_builder.add_text_field("name", TEXT | STORED);
        let content_field = schema_builder.add_text_field("content", TEXT | STORED);
        let fingerprint_field = schema_builder.add_text_field("fingerprint", STRING | STORED);
        let schema = schema_builder.build();

        let index = if index_path.exists() {
            Index::open_in_dir(&index_path).context("Failed to open existing index")?
        } else {
            fs::create_dir_all(&index_path)
                .with_context(|| format!("Failed to create index dir: {}", index_path.display()))?;
            Index::create_in_dir(&index_path, schema).context("Failed to create index")?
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
        let mut writer = writer(&self.index)?;
        let reader = self.index.reader()?;
        let num_docs = reader.searcher().num_docs();

        if snapshot.is_none() && num_docs == 0 && !catalogued_paths.is_empty() {
            let files = catalogued_paths
                .iter()
                .filter(|path| is_indexable(path, &self.file_types) && source::is_file(path))
                .cloned()
                .collect::<Vec<_>>();
            index_files(
                &writer,
                &files,
                self.path_field,
                self.name_field,
                self.content_field,
                self.fingerprint_field,
            )?;
            writer.commit()?;
        } else {
            incremental_update(self, &mut writer, catalogued_paths, snapshot)?;
        }
        Ok(())
    }
}

#[must_use]
pub fn file_fingerprint(path: &Path) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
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

#[must_use]
pub fn is_indexable(path: &Path, file_types: &RegisteredFileTypes) -> bool {
    file_types
        .capabilities(path)
        .is_some_and(|capabilities| capabilities.text_search)
}

pub fn index_files(
    writer: &IndexWriter,
    paths: &[PathBuf],
    path_field: Field,
    name_field: Field,
    content_field: Field,
    fingerprint_field: Field,
) -> tantivy::Result<()> {
    for path in paths {
        let name = display_name(path);
        let content = source::read_to_string(path).unwrap_or_default();
        let fp = file_fingerprint(path);
        writer.add_document(doc!(
            path_field => path.to_string_lossy().as_ref(),
            name_field => name,
            content_field => content.as_str(),
            fingerprint_field => fp.to_string(),
        ))?;
    }
    Ok(())
}

pub fn add_files(
    writer: &IndexWriter,
    files: &HashMap<PathBuf, u64>,
    snapshot: Option<&source::Snapshot>,
    path_field: Field,
    name_field: Field,
    content_field: Field,
    fingerprint_field: Field,
) -> tantivy::Result<()> {
    for (path, fp) in files {
        let name = display_name(path);
        let content = snapshot.map_or_else(
            || source::read_to_string(path).unwrap_or_default(),
            |files| {
                files
                    .get(path)
                    .and_then(|file| file.body.clone())
                    .unwrap_or_default()
            },
        );
        writer.add_document(doc!(
            path_field => path.to_string_lossy().as_ref(),
            name_field => name,
            content_field => content.as_str(),
            fingerprint_field => fp.to_string(),
        ))?;
    }
    Ok(())
}

fn fingerprint(path: &Path, snapshot: Option<&source::Snapshot>) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    if let Some(files) = snapshot {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        files.get(path)?.body.as_ref()?.as_bytes().hash(&mut hash);
        Some(hash.finish())
    } else {
        source::is_file(path).then(|| file_fingerprint(path))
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
        name_field,
        content_field,
        fingerprint_field,
        ref file_types,
    } = *indexer;
    let reader = index.reader()?;
    let searcher = reader.searcher();

    let current: HashMap<PathBuf, u64> = catalogued_paths
        .iter()
        .filter(|path| is_indexable(path, file_types))
        .filter_map(|path| fingerprint(path, snapshot).map(|fp| (path.clone(), fp)))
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

    add_files(
        writer,
        &changed_files,
        snapshot,
        path_field,
        name_field,
        content_field,
        fingerprint_field,
    )?;

    writer.commit()?;
    Ok(())
}
