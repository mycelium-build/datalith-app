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

pub struct Indexer {
    pub(crate) index: Index,
    pub(crate) path_field: Field,
    pub(crate) name_field: Field,
    pub(crate) content_field: Field,
    pub(crate) fingerprint_field: Field,
    file_types: RegisteredFileTypes,
}

fn open_writer(index: &Index) -> tantivy::Result<IndexWriter> {
    let writer = index.writer(INDEX_WRITER_BUDGET)?;
    // Tantivy refuses to overwrite the delete bitmap that an interrupted commit leaves behind.
    writer.garbage_collect_files().wait()?;
    Ok(writer)
}

impl Indexer {
    pub(crate) fn apply(&self, removed: &[PathBuf], changed: &[PathBuf]) -> tantivy::Result<()> {
        let mut writer = open_writer(&self.index)?;
        for path in removed.iter().chain(changed) {
            writer.delete_term(Term::from_field_text(
                self.path_field,
                &path.to_string_lossy(),
            ));
        }
        let files = changed
            .iter()
            .filter(|path| is_indexable(path, &self.file_types) && source::is_file(path))
            .map(|path| (path.clone(), file_fingerprint(path)))
            .collect();
        add_files(
            &writer,
            &files,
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

    pub(crate) fn synchronize(&self, catalogued_paths: &[PathBuf]) -> Result<()> {
        let reader = self.index.reader()?;
        let num_docs = reader.searcher().num_docs();

        if num_docs == 0 && !catalogued_paths.is_empty() {
            let mut writer = open_writer(&self.index)?;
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
            incremental_update(
                &self.index,
                catalogued_paths,
                self.path_field,
                self.name_field,
                self.content_field,
                self.fingerprint_field,
                &self.file_types,
            )?;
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
    path_field: Field,
    name_field: Field,
    content_field: Field,
    fingerprint_field: Field,
) -> tantivy::Result<()> {
    for (path, fp) in files {
        let name = display_name(path);
        let content = source::read_to_string(path).unwrap_or_default();
        writer.add_document(doc!(
            path_field => path.to_string_lossy().as_ref(),
            name_field => name,
            content_field => content.as_str(),
            fingerprint_field => fp.to_string(),
        ))?;
    }
    Ok(())
}

pub fn incremental_update(
    index: &Index,
    catalogued_paths: &[PathBuf],
    path_field: Field,
    name_field: Field,
    content_field: Field,
    fingerprint_field: Field,
    file_types: &RegisteredFileTypes,
) -> tantivy::Result<()> {
    let reader = index.reader()?;
    let searcher = reader.searcher();

    let current: HashMap<PathBuf, u64> = catalogued_paths
        .iter()
        .filter(|path| is_indexable(path, file_types) && source::is_file(path))
        .map(|path| (path.clone(), file_fingerprint(path)))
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

    let mut writer = open_writer(index)?;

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
        &writer,
        &changed_files,
        path_field,
        name_field,
        content_field,
        fingerprint_field,
    )?;

    writer.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_interrupted_before_publishing_does_not_block_the_next_one() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("index-replay-{:032x}", rand::random::<u128>()));
        fs::create_dir(&root)?;
        let paths = [root.join("first.md"), root.join("second.md")];
        for path in &paths {
            fs::write(path, "text")?;
        }
        let open =
            || Indexer::open_existing(&root, datalith_core::file_types::registered_file_types());
        let index = open()?;
        let mut single_segment_writer = index
            .index
            .writer_with_num_threads(1, INDEX_WRITER_BUDGET)?;
        index_files(
            &single_segment_writer,
            &paths,
            index.path_field,
            index.name_field,
            index.content_field,
            index.fingerprint_field,
        )?;
        single_segment_writer.commit()?;
        drop(single_segment_writer);

        let meta = crate::environment::vault_dir(&root)?.join("search_index/meta.json");
        let unpublished = fs::read(&meta)?;
        index.apply(&[], &paths[..1])?;
        drop(index);
        fs::write(meta, unpublished)?;

        let index = open()?;
        index.apply(&[], &paths[..1])?;
        anyhow::ensure!(index.index.reader()?.searcher().num_docs() == 2);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
