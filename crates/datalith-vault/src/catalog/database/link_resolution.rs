use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use turso::Value;

use super::{Backlink, CatalogDatabase, escape_like_pattern, link_key, path_text};
use datalith_core::links;

impl CatalogDatabase {
    pub(crate) async fn resolve_path(&self, authored: &str) -> Result<Option<PathBuf>> {
        let mut answers = self
            .resolve_paths(BTreeSet::from([authored.into()]))
            .await?;
        Ok(answers.remove(authored).flatten())
    }

    pub(crate) async fn resolve_paths(
        &self,
        targets: BTreeSet<String>,
    ) -> Result<BTreeMap<String, Option<PathBuf>>> {
        self.db
            .read(async |connection| {
                let mut statement = connection.prepare(RESOLVE_SQL).await?;
                let mut answers = BTreeMap::new();
                for target in targets {
                    let key = link_key(&links::normalized_target(&target));
                    let path = resolve_key(&mut statement, &key).await?;
                    answers.insert(target, path.map(|path| self.root.join(path)));
                }
                Ok(answers)
            })
            .await
    }

    pub(crate) async fn backlinks_under(&self, target: &Path) -> Result<Vec<Backlink>> {
        let relative_target = target
            .strip_prefix(&self.root)
            .context("Rename target is outside the Vault")?;
        let relative_target = relative_target.to_string_lossy().replace('\\', "/");
        let descendant_pattern = format!("{}/%", escape_like_pattern(&relative_target));
        self.db
            .read(async |connection| {
                let mut rows = connection
                    .query(
                        "SELECT source_path, ordinal, target, target_path \
                         FROM wiki_links \
                         WHERE target_path = ? \
                            OR target_path LIKE ? ESCAPE '\\' \
                         ORDER BY source_path, ordinal",
                        turso::params![relative_target, descendant_pattern],
                    )
                    .await?;
                let mut backlinks = Vec::new();
                while let Some(row) = rows.next().await? {
                    backlinks.push(Backlink {
                        source: PathBuf::from(row.get::<String>(0)?),
                        ordinal: usize::try_from(row.get::<i64>(1)?)?,
                        authored_target: row.get::<String>(2)?,
                        target_path: PathBuf::from(row.get::<String>(3)?),
                    });
                }
                Ok(backlinks)
            })
            .await
    }
}

const RESOLVE_SQL: &str = "SELECT path FROM documents \
    WHERE stem_key = ?1 \
    ORDER BY length(path) - length(replace(path, '/', '')) ASC, \
             CASE WHEN lower(extension) = 'md' THEN 0 ELSE 1 END ASC, \
             lower(path) ASC, path ASC";

async fn resolve_key(statement: &mut turso::Statement, key: &str) -> Result<Option<String>> {
    let name = key.rsplit('/').next().unwrap_or(key);
    if let Some((stem, _)) = name.rsplit_once('.') {
        let mut rows = statement.query([stem]).await?;
        while let Some(row) = rows.next().await? {
            let path = row.get::<String>(0)?;
            if Path::new(&link_key(&path)).ends_with(key) {
                return Ok(Some(path));
            }
        }
    }
    let mut rows = statement.query([name]).await?;
    while let Some(row) = rows.next().await? {
        let path = row.get::<String>(0)?;
        if Path::new(&link_key(&path))
            .with_extension("")
            .ends_with(key)
        {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

pub(super) async fn resolve_links(
    connection: &turso::Connection,
    targets: BTreeSet<String>,
) -> Result<()> {
    let mut lookup = connection.prepare(RESOLVE_SQL).await?;
    let mut update = connection
        .prepare("UPDATE wiki_links SET target_path = ? WHERE target_key = ?")
        .await?;
    for key in targets {
        let path = resolve_key(&mut lookup, &key).await?;
        let path = path.map_or(Value::Null, Value::Text);
        update.execute(turso::params![path, key]).await?;
    }
    Ok(())
}

fn link_target_candidates(path: &Path) -> BTreeSet<String> {
    let mut candidates = BTreeSet::new();
    candidates.insert(path_text(path));
    candidates.insert(path_text(&path.with_extension("")));
    if let Some(file_name) = path.file_name() {
        candidates.insert(file_name.to_string_lossy().into_owned());
    }
    if let Some(file_stem) = path.file_stem() {
        candidates.insert(file_stem.to_string_lossy().into_owned());
    }
    candidates
}

pub(super) async fn collect_matching_targets(
    connection: &turso::Connection,
    added: &BTreeSet<String>,
    targets: &mut BTreeSet<String>,
) -> Result<()> {
    let mut statement = connection
        .prepare("SELECT 1 FROM wiki_links WHERE target_key = ? LIMIT 1")
        .await?;
    for path in added {
        for candidate in link_target_candidates(Path::new(path)) {
            let key = link_key(&candidate);
            if statement
                .query([key.as_str()])
                .await?
                .next()
                .await?
                .is_some()
            {
                targets.insert(key);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use turso::params;

    use super::*;

    async fn insert_document(
        connection: &turso::Connection,
        path: &str,
        extension: &str,
        folder: &str,
    ) {
        let label = super::super::document::display_label(Path::new(path), extension);
        connection
            .execute(
                "INSERT INTO documents(path, extension, folder, label, label_key, path_key, stem_key, \
                                        size_bytes, modified_ns, metadata) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, 0, 0, NULL)",
                params![
                    path,
                    extension,
                    folder,
                    label.clone(),
                    label.to_lowercase(),
                    path.to_lowercase(),
                    super::super::stem_key(Path::new(path))
                ],
            )
            .await
            .unwrap();
    }

    #[test]
    fn resolves_dotted_and_accented_targets() {
        let root =
            std::env::temp_dir().join(format!("datalith-catalog-dotted-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let connection = database.connection().await.unwrap();
            for (path, extension, folder) in [
                ("a/Projets/v1.2 notes.md", "md", "a/Projets"),
                ("photo.png.md", "md", ""),
                ("images/photo.png", "png", "images"),
                ("École.md", "md", ""),
                ("Re\u{301}sume\u{301}.md", "md", ""),
                ("ΛΟΓΟΣ.md", "md", ""),
            ] {
                insert_document(&connection, path, extension, folder).await;
            }
            for (target, path) in [
                ("v1.2 notes", Some("a/Projets/v1.2 notes.md")),
                (
                    "Projets/v1.2 notes#Plan|title",
                    Some("a/Projets/v1.2 notes.md"),
                ),
                ("photo.png", Some("images/photo.png")),
                ("école", Some("École.md")),
                ("ecole", None),
                ("Résumé", Some("Re\u{301}sume\u{301}.md")),
                ("ΛΟΓΟΣ", Some("ΛΟΓΟΣ.md")),
                ("ΛΟΓΟΣ.md", Some("ΛΟΓΟΣ.md")),
            ] {
                assert_eq!(
                    database.resolve_path(target).await.unwrap(),
                    path.map(|path| root.join(path)),
                    "{target}"
                );
            }
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolves_links_from_catalogued_paths_using_ambiguity_order() {
        let root =
            std::env::temp_dir().join(format!("datalith-catalog-resolve-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let connection = database.connection().await.unwrap();
            for (path, extension, folder) in [
                ("Note.txt", "txt", ""),
                ("a/Note.md", "md", "a"),
                ("b/Other.txt", "txt", "b"),
                ("c/Other.md", "md", "c"),
                ("a/Same.md", "md", "a"),
                ("b/Same.md", "md", "b"),
            ] {
                insert_document(&connection, path, extension, folder).await;
            }

            assert_eq!(
                database.resolve_path("Note").await.unwrap(),
                Some(root.join("Note.txt"))
            );
            assert_eq!(
                database.resolve_path("Other").await.unwrap(),
                Some(root.join("c/Other.md"))
            );
            assert_eq!(
                database.resolve_path("Same").await.unwrap(),
                Some(root.join("a/Same.md"))
            );
            assert_eq!(
                database.resolve_path("a/Same").await.unwrap(),
                Some(root.join("a/Same.md"))
            );
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolves_qualified_targets_by_exact_path_then_suffix() {
        let root =
            std::env::temp_dir().join(format!("datalith-catalog-suffix-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let connection = database.connection().await.unwrap();
            for (path, extension, folder) in [
                (
                    "examples/bases/notes/covers/x.png",
                    "png",
                    "examples/bases/notes/covers",
                ),
                ("a/covers/x.png", "png", "a/covers"),
                ("nested/covZZers/x.png", "png", "nested"),
                ("docs/covers/pic.md", "md", "docs/covers"),
                ("deep/docs/covers/pic.md", "md", "deep/docs/covers"),
            ] {
                insert_document(&connection, path, extension, folder).await;
            }

            // Suffix match resolves into the vault, fewest folders first.
            assert_eq!(
                database.resolve_path("covers/x.png").await.unwrap(),
                Some(root.join("a/covers/x.png"))
            );
            // Suffix matches are slash-anchored: `ers/x.png` must not match
            // inside the `covZZers` component.
            assert_eq!(database.resolve_path("ers/x.png").await.unwrap(), None);
            // LIKE metacharacters in the target are literal: `cov%ers` must
            // not match `covZZers` through a wildcard.
            assert_eq!(database.resolve_path("cov%ers/x.png").await.unwrap(), None);
            // Qualified targets without an extension match note paths.
            assert_eq!(
                database.resolve_path("covers/pic").await.unwrap(),
                Some(root.join("docs/covers/pic.md"))
            );
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn backlink_descendant_query_treats_like_wildcards_as_path_text() {
        let root =
            std::env::temp_dir().join(format!("datalith-backlinks-like-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        pollster::block_on(async {
            let database = CatalogDatabase::open(&root).await.unwrap();
            let connection = database.connection().await.unwrap();
            for (path, folder) in [
                ("Source.md", ""),
                ("Other.md", ""),
                ("%_/Target.md", "%_"),
                ("ab/Target.md", "ab"),
            ] {
                insert_document(&connection, path, "md", folder).await;
            }
            connection
                .execute(
                    "INSERT INTO wiki_links(source_path, ordinal, target, target_key, target_path) \
                     VALUES ('Source.md', 0, '%_/Target', '%_/target', '%_/Target.md'), \
                            ('Other.md', 0, 'ab/Target', 'ab/target', 'ab/Target.md')",
                    (),
                )
                .await
                .unwrap();

            let backlinks = database.backlinks_under(&root.join("%_")).await.unwrap();

            assert_eq!(backlinks.len(), 1);
            assert_eq!(backlinks[0].source, PathBuf::from("Source.md"));
            assert_eq!(backlinks[0].target_path, PathBuf::from("%_/Target.md"));
        });
        let _ = fs::remove_dir_all(root);
    }
}
