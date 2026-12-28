//! Vector database schema definition and binary vector encoding helpers.

use anyhow::{Result, ensure};

use crate::db::{SchemaMismatchPolicy, SchemaSpec};

pub(super) const SCHEMA: SchemaSpec<'static> = SchemaSpec {
    version: 1,
    on_mismatch: SchemaMismatchPolicy::Error,
    ddl: r"
        CREATE TABLE IF NOT EXISTS store_meta (
            id                   INTEGER PRIMARY KEY CHECK (id = 1),
            store_id             TEXT NOT NULL,
            provider             TEXT NOT NULL,
            model_id             TEXT NOT NULL,
            requested_dimensions INTEGER,
            dimensions           INTEGER NOT NULL,
            chunk_size           INTEGER NOT NULL,
            chunk_overlap        INTEGER NOT NULL,
            created_ns           INTEGER NOT NULL,
            updated_ns           INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS indexed_documents (
            path        TEXT PRIMARY KEY,
            size_bytes  INTEGER NOT NULL,
            modified_ns INTEGER NOT NULL,
            updated_ns  INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS chunk_vectors (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            path        TEXT NOT NULL REFERENCES indexed_documents(path) ON DELETE CASCADE,
            chunk_index INTEGER NOT NULL,
            embedding   BLOB NOT NULL,
            UNIQUE (path, chunk_index)
        );
        CREATE INDEX IF NOT EXISTS chunk_vectors_path_idx ON chunk_vectors(path);

        CREATE TABLE IF NOT EXISTS chunk_contents (
            chunk_id    INTEGER PRIMARY KEY REFERENCES chunk_vectors(id) ON DELETE CASCADE,
            heading     TEXT NOT NULL DEFAULT '',
            content     TEXT NOT NULL,
            char_start  INTEGER NOT NULL,
            char_end    INTEGER NOT NULL
        );
    ",
};

/// Encode a dense `f32` slice as raw native-endian bytes accepted directly by Turso's
/// `vector8(?)` / `vector32(?)` without JSON text serialization.
///
/// # Errors
///
/// Returns an error if the vector is empty or contains non-finite values.
pub(super) fn encode_vector_blob(vector: &[f32]) -> Result<Vec<u8>> {
    ensure!(!vector.is_empty(), "Embedding vector cannot be empty");
    let mut out = Vec::with_capacity(vector.len().saturating_mul(std::mem::size_of::<f32>()));
    for &value in vector {
        ensure!(
            value.is_finite(),
            "Embedding vector contains non-finite value"
        );
        out.extend_from_slice(&value.to_ne_bytes());
    }
    Ok(out)
}
