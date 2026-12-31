use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use rayon::prelude::*;
use turso::Value;

use super::link_resolution::{collect_matching_targets, link_target_candidates, resolve_links};
use super::{CatalogDatabase, SynchronizedFiles, path_text};
use crate::source;
use datalith_core::file_types::RegisteredFileTypes;
use datalith_core::links;

const BATCH_SIZE: usize = 64;

#[derive(Clone, Debug)]
pub(super) struct LinkTarget {
    pub(super) target: String,
    pub(super) is_embed: bool,
}

pub(super) struct TrackedDocument {
    pub(super) path: PathBuf,
    pub(super) extension: String,
    pub(super) folder: String,
    pub(super) size_bytes: i64,
    pub(super) modified_ns: i64,
    pub(super) created_ns: i64,
    pub(super) metadata: Option<serde_json::Value>,
    pub(super) links: Vec<LinkTarget>,
}

#[derive(Clone, Copy)]
struct StoredMeta {
    size_bytes: i64,
    modified_ns: i64,
    created_ns: i64,
}

impl TrackedDocument {
    fn read(
        root: &Path,
        path: &Path,
        file_types: &RegisteredFileTypes,
        snapshot: Option<&source::Snapshot>,
        stored: &HashMap<String, StoredMeta>,
    ) -> Option<Self> {
        let capabilities = file_types.capabilities(path)?;
        let relative = path.strip_prefix(root).ok()?.to_path_buf();
        let provider = snapshot.and_then(|files| files.get(&relative));
        let embedded_bytes = if snapshot.is_some() {
            Some(std::borrow::Cow::Borrowed(
                provider?.body.as_deref().unwrap_or_default().as_bytes(),
            ))
        } else if source::is_read_only(path) {
            Some(source::read(path).ok()?)
        } else {
            None
        };
        let metadata = if embedded_bytes.is_some() {
            None
        } else {
            Some(fs::metadata(path).ok()?)
        };
        let needs_text =
            capabilities.text_search || capabilities.wiki_links || capabilities.yaml_frontmatter;
        let content = if needs_text {
            Some(match &embedded_bytes {
                Some(bytes) => String::from_utf8(bytes.to_vec()).ok()?,
                None => source::read_to_string(path).ok()?,
            })
        } else {
            None
        };
        let document_metadata = content
            .as_deref()
            .filter(|_| capabilities.yaml_frontmatter)
            .and_then(frontmatter_metadata);
        let document_links = content
            .as_deref()
            .filter(|_| capabilities.wiki_links)
            .map_or_default(|content| {
                links::occurrences(content)
                    .into_iter()
                    .map(|occurrence| LinkTarget {
                        target: occurrence.target,
                        is_embed: occurrence.is_embed,
                    })
                    .collect()
            });
        let extension = relative.extension()?.to_str()?.to_lowercase();
        let folder = relative
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_default(|parent| parent.to_string_lossy().replace('\\', "/"));
        let modified_ns = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_default(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX));
        let created_ns = metadata
            .as_ref()
            .map_or(super::UNKNOWN_CREATION, |metadata| {
                metadata
                    .created()
                    .ok()
                    .and_then(|created| created.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or_default(|duration| {
                        i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
                    })
            });
        let size_bytes = match (&embedded_bytes, &metadata) {
            (Some(bytes), _) => i64::try_from(bytes.len()).unwrap_or(i64::MAX),
            (_, Some(metadata)) => i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            (None, None) => return None,
        };
        Some(Self {
            extension,
            folder,
            size_bytes: provider
                .and_then(|file| file.size_bytes)
                .map_or(size_bytes, |size| i64::try_from(size).unwrap_or(i64::MAX)),
            modified_ns: provider
                .and_then(|file| file.modified_ns)
                .unwrap_or(modified_ns),
            // Saves and deferred verification have bytes but no new listing.
            created_ns: provider.map_or(created_ns, |file| {
                file.created_ns
                    .or_else(|| stored.get(&path_text(&relative)).map(|old| old.created_ns))
                    .unwrap_or(super::UNKNOWN_CREATION)
            }),
            path: relative,
            metadata: document_metadata,
            links: document_links,
        })
    }

    /// Read only filesystem metadata; embedded resources are reparsed on each catalog open.
    pub(super) fn read_meta_only(
        path: &Path,
        file_types: &RegisteredFileTypes,
    ) -> Option<(i64, i64)> {
        file_types.capabilities(path)?;
        if source::is_read_only(path) {
            return None;
        }
        let metadata = fs::metadata(path).ok()?;
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_default(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX));
        let size_bytes = i64::try_from(metadata.len()).unwrap_or(i64::MAX);
        Some((size_bytes, modified_ns))
    }
}

fn frontmatter_metadata(content: &str) -> Option<serde_json::Value> {
    let normalized = content.replace("\r\n", "\n");
    let rest = normalized.strip_prefix("---\n")?;
    let closing = rest.find("\n---")?;
    let yaml = rest.get(..closing)?;
    yaml_serde::from_str::<serde_json::Value>(yaml)
        .ok()
        .filter(serde_json::Value::is_object)
}

impl CatalogDatabase {
    pub(crate) async fn provider_dates(&self) -> Result<Vec<(PathBuf, i64)>> {
        self.db
            .read(async |connection| {
                let mut rows = connection
                    .query("SELECT path, created_ns FROM documents", ())
                    .await?;
                let mut dates = Vec::new();
                while let Some(row) = rows.next().await? {
                    dates.push((PathBuf::from(row.get::<String>(0)?), row.get::<i64>(1)?));
                }
                Ok(dates)
            })
            .await
    }

    pub(crate) async fn update_dates(&self, changes: Vec<(PathBuf, i64)>) -> Result<()> {
        self.db
            .write(async |connection| {
                let mut update = connection
                    .prepare("UPDATE documents SET created_ns = ? WHERE path = ?")
                    .await?;
                for (path, date) in changes {
                    update.execute((date, path_text(&path))).await?;
                }
                Ok(())
            })
            .await
    }

    pub(crate) async fn stored_paths(&self) -> Result<Vec<PathBuf>> {
        self.db
            .read(async |connection| {
                let mut rows = connection
                    .query("SELECT path FROM documents ORDER BY path", ())
                    .await?;
                let mut paths = Vec::new();
                while let Some(row) = rows.next().await? {
                    paths.push(self.root.join(row.get::<String>(0)?));
                }
                Ok(paths)
            })
            .await
    }

    pub(crate) async fn stored_document_stats(&self) -> Result<Vec<(PathBuf, i64, i64)>> {
        self.db
            .read(async |connection| {
                let mut rows = connection
                    .query(
                        "SELECT path, size_bytes, modified_ns FROM documents ORDER BY path",
                        (),
                    )
                    .await?;
                let mut stats = Vec::new();
                while let Some(row) = rows.next().await? {
                    stats.push((
                        self.root.join(row.get::<String>(0)?),
                        row.get::<i64>(1)?,
                        row.get::<i64>(2)?,
                    ));
                }
                Ok(stats)
            })
            .await
    }

    pub(crate) async fn synchronize(
        &self,
        removed: &[PathBuf],
        changed: &[PathBuf],
        file_types: &RegisteredFileTypes,
    ) -> Result<SynchronizedFiles> {
        self.synchronize_snapshot(removed, changed, file_types, None)
            .await
    }

    pub(crate) async fn synchronize_snapshot(
        &self,
        removed: &[PathBuf],
        changed: &[PathBuf],
        file_types: &RegisteredFileTypes,
        snapshot: Option<&source::Snapshot>,
    ) -> Result<SynchronizedFiles> {
        let root = &self.root;
        self.db
            .write(async |connection| {
                if snapshot.is_some() && changed.len() >= BATCH_SIZE {
                    index_provider_stems(connection).await?;
                }
                // load stored meta data
                let stored_meta =
                    load_stored_meta(connection, root, changed, removed, snapshot.is_some())
                        .await?;

                // compare stored metadata with actual file metadata
                let (truly_changed, unchanged) = if snapshot.is_some() {
                    (changed.to_vec(), Vec::new())
                } else {
                    partition_changed(changed, root, &stored_meta, file_types)
                };

                // read full content for truly changed files
                let mut documents: Vec<TrackedDocument> = truly_changed
                    .par_iter()
                    .filter_map(|path| {
                        TrackedDocument::read(root, path, file_types, snapshot, &stored_meta)
                    })
                    .collect();
                let changed_document_count = documents.len();

                // for unchanged files, reconstruct TrackedDocument from stored metadata
                documents.extend(reconstruct_unchanged(root, &unchanged, &stored_meta));

                let document_paths = documents
                    .iter()
                    .map(|document| path_text(&document.path))
                    .collect::<BTreeSet<_>>();
                let changed_paths = changed
                    .iter()
                    .filter_map(|path| path.strip_prefix(root).ok())
                    .map(path_text)
                    .collect::<BTreeSet<_>>();
                let removed_paths = removed
                    .iter()
                    .filter_map(|path| path.strip_prefix(root).ok())
                    .map(path_text)
                    .collect::<BTreeSet<_>>();

                let stored_affected_paths: BTreeSet<String> = changed_paths
                    .iter()
                    .chain(&removed_paths)
                    .filter(|p| stored_meta.contains_key(p.as_str()))
                    .cloned()
                    .collect();

                let removed_affected_paths = stored_affected_paths
                    .iter()
                    .filter(|path| removed_paths.contains(*path) || !document_paths.contains(*path))
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let added_affected_paths = document_paths
                    .iter()
                    .filter(|path| !stored_affected_paths.contains(*path))
                    .cloned()
                    .collect::<BTreeSet<_>>();

                let mut affected_targets = documents
                    .iter()
                    .flat_map(|document| document.links.iter().map(|link| link.target.clone()))
                    .collect::<BTreeSet<String>>();
                for path in &removed_affected_paths {
                    let mut rows = connection
                        .query(
                            "SELECT DISTINCT target FROM wiki_links WHERE target_path = ?",
                            [path.as_str()],
                        )
                        .await?;
                    while let Some(row) = rows.next().await? {
                        affected_targets.insert(row.get::<String>(0)?);
                    }
                }
                for relative in &added_affected_paths {
                    collect_matching_targets(
                        connection,
                        link_target_candidates(Path::new(relative)),
                        &mut affected_targets,
                    )
                    .await?;
                }

                // batch delete removed/changed documents
                let to_delete: Vec<&str> = removed_paths
                    .iter()
                    .chain(changed_paths.difference(&document_paths))
                    .map(String::as_str)
                    .collect();
                batch_delete_documents(connection, &to_delete).await?;

                let (changed_documents, _) = documents.split_at(changed_document_count);
                upsert_documents_and_links(connection, changed_documents).await?;

                resolve_links(connection, affected_targets).await?;

                Ok(synchronized_paths(&documents, changed_document_count, root))
            })
            .await
    }
}

// A provider scan resolves many bare links against the same file stems.
// Index the exact expression used to find those candidates.
async fn index_provider_stems(connection: &turso::Connection) -> Result<()> {
    let sql = format!(
        "CREATE INDEX IF NOT EXISTS documents_stem_idx ON documents(lower({}))",
        super::FILE_NAME_SQL
    );
    connection.execute(sql, ()).await?;
    Ok(())
}

fn partition_changed(
    changed: &[PathBuf],
    root: &Path,
    stored_meta: &HashMap<String, StoredMeta>,
    file_types: &RegisteredFileTypes,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    changed
        .par_iter()
        .filter(|path| path.strip_prefix(root).is_ok())
        .cloned()
        .partition(|path| {
            let relative = path.strip_prefix(root).unwrap_or(path);
            let relative_str = relative.to_string_lossy().replace('\\', "/");
            stored_meta.get(relative_str.as_str()).is_none_or(|stored| {
                TrackedDocument::read_meta_only(path, file_types).is_none_or(|(size, mtime)| {
                    size != stored.size_bytes || mtime != stored.modified_ns
                })
            })
        })
}

fn reconstruct_unchanged(
    root: &Path,
    unchanged: &[PathBuf],
    stored_meta: &HashMap<String, StoredMeta>,
) -> Vec<TrackedDocument> {
    let mut documents = Vec::new();
    for path in unchanged {
        let Some(relative) = path.strip_prefix(root).ok() else {
            continue;
        };
        let relative_str = relative.to_string_lossy().replace('\\', "/");
        let Some(stored) = stored_meta.get(relative_str.as_str()) else {
            continue;
        };
        let extension = relative
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let folder = relative
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_default(|p| p.to_string_lossy().replace('\\', "/"));
        documents.push(TrackedDocument {
            path: relative.to_path_buf(),
            extension,
            folder,
            size_bytes: stored.size_bytes,
            modified_ns: stored.modified_ns,
            created_ns: stored.created_ns,
            metadata: None, // will be overwritten by existing DB row
            links: Vec::new(),
        });
    }
    documents
}

/// The label shown for a document in wiki-link suggestions.
///
/// Markdown files drop their extension; every other file keeps it.
/// Stored on the document row so matching
/// and duplicate detection share one definition of a label
/// instead of duplicating a SQL expression.
pub(super) fn display_label(path: &Path, extension: &str) -> String {
    let name = if extension.eq_ignore_ascii_case("md") {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn placeholders(count: usize) -> String {
    (1..=count)
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn synchronized_paths(
    documents: &[TrackedDocument],
    changed_count: usize,
    root: &Path,
) -> SynchronizedFiles {
    let (changed_documents, _) = documents.split_at(changed_count);
    let all = documents
        .iter()
        .map(|document| root.join(&document.path))
        .collect();
    let changed = changed_documents
        .iter()
        .map(|document| root.join(&document.path))
        .collect();
    SynchronizedFiles { all, changed }
}

async fn batch_delete_documents(connection: &turso::Connection, to_delete: &[&str]) -> Result<()> {
    for chunk in to_delete.chunks(BATCH_SIZE) {
        let placeholders = placeholders(chunk.len());
        let sql = format!("DELETE FROM documents WHERE path IN ({placeholders})");
        let params: Vec<Value> = chunk.iter().map(|p| Value::Text(p.to_string())).collect();
        connection
            .execute(sql, turso::params_from_iter(params))
            .await?;
    }
    Ok(())
}

async fn upsert_documents_and_links(
    connection: &turso::Connection,
    documents: &[TrackedDocument],
) -> Result<()> {
    for chunk in documents.chunks(BATCH_SIZE) {
        // batch document upserts
        let mut value_groups = Vec::new();
        let mut params: Vec<Value> = Vec::new();
        for document in chunk {
            let relative = path_text(&document.path);
            let label = display_label(&document.path, &document.extension);
            let metadata_json = document
                .metadata
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            // metadata is optional: bind it twice
            // - once for the NULL test,
            // - once for the jsonb() conversion
            // so a single NULL maps to a NULL column value.
            value_groups.push(
                "(?, ?, ?, ?, ?, ?, ?, ?, ?, CASE WHEN ? IS NULL THEN NULL ELSE jsonb(?) END)",
            );
            params.push(Value::Text(relative.clone()));
            params.push(Value::Text(document.extension.clone()));
            params.push(Value::Text(document.folder.clone()));
            params.push(Value::Text(label.clone()));
            params.push(Value::Text(label.to_lowercase()));
            params.push(Value::Text(relative.to_lowercase()));
            params.push(Value::Integer(document.size_bytes));
            params.push(Value::Integer(document.modified_ns));
            params.push(Value::Integer(document.created_ns));
            params.push(metadata_json.clone().map_or(Value::Null, Value::Text));
            params.push(metadata_json.map_or(Value::Null, Value::Text));
        }
        let sql = format!(
            "INSERT INTO documents(path, extension, folder, label, label_key, path_key, \
                                 size_bytes, modified_ns, created_ns, metadata) \
             VALUES {} \
             ON CONFLICT(path) DO UPDATE SET \
                extension=excluded.extension, \
                folder=excluded.folder, \
                label=excluded.label, \
                label_key=excluded.label_key, \
                path_key=excluded.path_key, \
                size_bytes=excluded.size_bytes, \
                modified_ns=excluded.modified_ns, \
                created_ns=excluded.created_ns, \
                metadata=excluded.metadata",
            value_groups.join(", ")
        );
        connection
            .execute(sql, turso::params_from_iter(params))
            .await?;

        // batch delete old links for this chunk
        let chunk_paths: Vec<String> = chunk.iter().map(|d| path_text(&d.path)).collect();
        for delete_chunk in chunk_paths.chunks(BATCH_SIZE) {
            let placeholders = placeholders(delete_chunk.len());
            let sql = format!("DELETE FROM wiki_links WHERE source_path IN ({placeholders})");
            let params: Vec<Value> = delete_chunk
                .iter()
                .map(|p| Value::Text(p.clone()))
                .collect();
            connection
                .execute(sql, turso::params_from_iter(params))
                .await?;
        }

        // batch wiki link inserts
        let all_links: Vec<(String, i64, String, bool)> = chunk
            .iter()
            .flat_map(|document| {
                let relative = path_text(&document.path);
                document
                    .links
                    .iter()
                    .enumerate()
                    .map(move |(ordinal, link)| {
                        (
                            relative.clone(),
                            i64::try_from(ordinal).unwrap_or(i64::MAX),
                            link.target.clone(),
                            link.is_embed,
                        )
                    })
            })
            .collect();
        for link_chunk in all_links.chunks(BATCH_SIZE) {
            let mut link_values = Vec::new();
            let mut link_params: Vec<Value> = Vec::new();
            for (source, ordinal, target, is_embed) in link_chunk {
                link_values.push("(?, ?, ?, NULL, ?)");
                link_params.push(Value::Text(source.clone()));
                link_params.push(Value::Integer(*ordinal));
                link_params.push(Value::Text(target.clone()));
                link_params.push(Value::Integer(i64::from(*is_embed)));
            }
            let link_sql = format!(
                "INSERT INTO wiki_links(source_path, ordinal, target, target_path, is_embed) VALUES {}",
                link_values.join(", ")
            );
            connection
                .execute(link_sql, turso::params_from_iter(link_params))
                .await?;
        }
    }
    Ok(())
}

async fn load_stored_meta(
    connection: &turso::Connection,
    root: &Path,
    changed: &[PathBuf],
    removed: &[PathBuf],
    provider: bool,
) -> Result<HashMap<String, StoredMeta>> {
    let filter = if provider && changed.len().saturating_add(removed.len()) <= BATCH_SIZE {
        changed
            .iter()
            .chain(removed)
            .filter_map(|path| path.strip_prefix(root).ok())
            .map(|path| Value::Text(path_text(path)))
            .collect()
    } else {
        Vec::new()
    };
    let mut sql = String::from("SELECT path, size_bytes, modified_ns, created_ns FROM documents");
    if !filter.is_empty() {
        use std::fmt::Write as _;
        write!(sql, " WHERE path IN ({})", placeholders(filter.len()))?;
    }
    let mut stored_rows = connection
        .query(sql, turso::params_from_iter(filter))
        .await?;
    let mut map = HashMap::new();
    while let Some(row) = stored_rows.next().await? {
        map.insert(
            row.get::<String>(0)?,
            StoredMeta {
                size_bytes: row.get::<i64>(1)?,
                modified_ns: row.get::<i64>(2)?,
                created_ns: row.get::<i64>(3)?,
            },
        );
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datalith_core::file_types::FileTypeCapabilities;

    fn markdown_file_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    #[test]
    fn source_edit_does_not_update_unrelated_link_resolutions() {
        let root = std::env::temp_dir().join(format!(
            "datalith-incremental-link-resolution-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source_a = root.join("SourceA.md");
        let source_b = root.join("SourceB.md");
        let target_a = root.join("TargetA.md");
        let target_b = root.join("TargetB.md");
        fs::write(&source_a, "[[TargetA]]").unwrap();
        fs::write(&source_b, "[[TargetB]]").unwrap();
        fs::write(&target_a, "").unwrap();
        fs::write(&target_b, "").unwrap();

        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let file_types = markdown_file_types();
            database
                .synchronize(
                    &[],
                    &[
                        source_a.clone(),
                        source_b.clone(),
                        target_a,
                        target_b.clone(),
                    ],
                    &file_types,
                )
                .await
                .unwrap();
            let connection = database.connection().await.unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE resolution_updates(source_path TEXT NOT NULL);
                         CREATE TRIGGER record_resolution_update
                         AFTER UPDATE OF target_path ON wiki_links
                         BEGIN
                             INSERT INTO resolution_updates(source_path) VALUES (NEW.source_path);
                         END;",
                )
                .await
                .unwrap();

            fs::write(&source_a, "edited [[TargetA]]").unwrap();
            database
                .synchronize(&[], std::slice::from_ref(&source_a), &file_types)
                .await
                .unwrap();

            let unrelated_updates: i64 = connection
                .query(
                    "SELECT count(*) FROM resolution_updates WHERE source_path = 'SourceB.md'",
                    (),
                )
                .await
                .unwrap()
                .next()
                .await
                .unwrap()
                .unwrap()
                .get(0)
                .unwrap();
            assert_eq!(unrelated_updates, 0);

            let mut rows = connection
                .query(
                    "SELECT target_path FROM wiki_links WHERE source_path = 'SourceA.md'",
                    (),
                )
                .await
                .unwrap();
            assert_eq!(
                rows.next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<String>(0)
                    .unwrap(),
                "TargetA.md"
            );
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn provider_batch_keeps_link_priority_across_reopen_and_deletion() {
        let root =
            std::env::temp_dir().join(format!("datalith-provider-stems-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let types = markdown_file_types();
        let mut files: source::Snapshot = (0..BATCH_SIZE)
            .map(|n| (PathBuf::from(format!("Notes/Note{n}.md")), None.into()))
            .collect();
        files.insert("Note1.md".into(), Some("[[note1]] [[Note2]]".into()).into());
        let paths = files.keys().map(|p| root.join(p)).collect::<Vec<_>>();
        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            database
                .synchronize_snapshot(&[], &paths, &types, Some(&files))
                .await
                .unwrap();
            drop(database);
            let database = CatalogDatabase::open(&root).await.unwrap();
            let top = root.join("Note1.md");
            let nested = root.join("Notes/Note1.md");
            assert_eq!(
                database.resolve_path("note1").await.unwrap(),
                Some(top.clone())
            );
            assert_eq!(database.backlinks_under(&top).await.unwrap().len(), 1);
            let mut update = source::Snapshot::new();
            update.insert("Other.md".into(), Some("[[Note1]]".into()).into());
            database
                .synchronize_snapshot(&[top], &[root.join("Other.md")], &types, Some(&update))
                .await
                .unwrap();
            assert_eq!(
                database.resolve_path("NOTE1").await.unwrap(),
                Some(nested.clone())
            );
            assert_eq!(database.backlinks_under(&nested).await.unwrap().len(), 1);
        });
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn link_resolution_tracks_added_and_removed_candidates() {
        let root = std::env::temp_dir().join(format!(
            "datalith-incremental-link-candidates-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("Source.md");
        let markdown_target = root.join("Target.md");
        let text_target = root.join("Target.txt");
        fs::write(&source, "[[Target]]").unwrap();
        fs::write(&text_target, "").unwrap();
        let capabilities = FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        };
        let file_types =
            RegisteredFileTypes::new([("md".into(), capabilities), ("txt".into(), capabilities)]);

        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            database
                .synchronize(&[], &[source.clone(), text_target.clone()], &file_types)
                .await
                .unwrap();
            let connection = database.connection().await.unwrap();

            let resolved_target = async || {
                connection
                    .query(
                        "SELECT target_path FROM wiki_links WHERE source_path = 'Source.md'",
                        (),
                    )
                    .await
                    .unwrap()
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<String>(0)
                    .unwrap()
            };
            assert_eq!(resolved_target().await, "Target.txt");

            fs::write(&markdown_target, "").unwrap();
            database
                .synchronize(&[], std::slice::from_ref(&markdown_target), &file_types)
                .await
                .unwrap();
            assert_eq!(resolved_target().await, "Target.md");

            fs::remove_file(&markdown_target).unwrap();
            database
                .synchronize(std::slice::from_ref(&markdown_target), &[], &file_types)
                .await
                .unwrap();
            assert_eq!(resolved_target().await, "Target.txt");
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn warm_resync_preserves_unchanged_document_metadata_and_links() {
        let root =
            std::env::temp_dir().join(format!("datalith-warm-resync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("Source.md");
        let target = root.join("Target.md");
        fs::write(&source, "---\ntitle: \"Keep me\"\n---\n\n[[Target]]").unwrap();
        fs::write(&target, "").unwrap();

        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let file_types = markdown_file_types();
            database
                .synchronize(&[], &[source.clone(), target.clone()], &file_types)
                .await
                .unwrap();

            // Re-sync the same files: the metadata fast pass classifies them unchanged,
            // and the batch upsert must not rewrite them.
            let result = database
                .synchronize(&[], &[source.clone(), target.clone()], &file_types)
                .await
                .unwrap();
            assert_eq!(result.changed, Vec::<PathBuf>::new());
            assert_eq!(result.all.len(), 2);

            let connection = database.connection().await.unwrap();
            let mut rows = connection
                .query(
                    "SELECT metadata FROM documents WHERE path = 'Source.md'",
                    (),
                )
                .await
                .unwrap();
            let row = rows.next().await.unwrap().unwrap();
            let metadata = match row.get_value(0).unwrap() {
                turso::Value::Text(json) => json,
                turso::Value::Blob(json) => String::from_utf8_lossy(&json).into_owned(),
                value => panic!("unexpected metadata value {value:?}"),
            };
            assert!(
                metadata.contains("Keep me"),
                "metadata must survive re-sync"
            );

            let connection = database.connection().await.unwrap();
            let mut rows = connection
                .query(
                    "SELECT target_path FROM wiki_links WHERE source_path = 'Source.md'",
                    (),
                )
                .await
                .unwrap();
            assert_eq!(
                rows.next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<String>(0)
                    .unwrap(),
                "Target.md"
            );
        });
        let _ = fs::remove_dir_all(root);
    }
}
