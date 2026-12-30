//! Catalog database schema definition.

use crate::db::{SchemaMismatchPolicy, SchemaSpec};

pub(super) const SCHEMA: SchemaSpec<'static> = SchemaSpec {
    // Reindex unchanged notes whose escaped alias was stored as a trailing slash.
    version: 6,
    on_mismatch: SchemaMismatchPolicy::Rebuild,
    ddl: r"
        CREATE TABLE IF NOT EXISTS documents (
            path        TEXT PRIMARY KEY,
            extension   TEXT NOT NULL,
            folder      TEXT NOT NULL,
            label       TEXT NOT NULL,
            label_key   TEXT NOT NULL,
            path_key    TEXT NOT NULL,
            size_bytes  INTEGER NOT NULL,
            modified_ns INTEGER NOT NULL,
            created_ns  INTEGER NOT NULL DEFAULT 0,
            metadata    BLOB
        );
        CREATE INDEX IF NOT EXISTS documents_extension_idx ON documents(extension);
        CREATE INDEX IF NOT EXISTS documents_folder_idx ON documents(folder);

        CREATE TABLE IF NOT EXISTS wiki_links (
            source_path TEXT NOT NULL REFERENCES documents(path) ON DELETE CASCADE ON UPDATE CASCADE,
            ordinal     INTEGER NOT NULL,
            target      TEXT NOT NULL,
            target_path TEXT REFERENCES documents(path) ON DELETE SET NULL ON UPDATE CASCADE,
            is_embed    INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (source_path, ordinal)
        );
        CREATE INDEX IF NOT EXISTS wiki_links_target_nocase_idx ON wiki_links(target COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS wiki_links_target_path_idx ON wiki_links(target_path);
    ",
};
