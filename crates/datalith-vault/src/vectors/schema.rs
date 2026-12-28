//! Vector database schema creation and vector serialization helpers.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Result, bail, ensure};

pub(super) const SCHEMA_VERSION: i64 = 1;

async fn read_schema_version(connection: &turso::Connection) -> Result<i64> {
    let mut rows = connection.query("PRAGMA user_version", ()).await?;
    Ok(rows
        .next()
        .await?
        .map(|row| row.get::<i64>(0))
        .transpose()?
        .unwrap_or_default())
}

/// Verify an existing vector DB has the expected schema version without executing any writes or DDL.
pub(super) async fn verify_schema_version(
    connection: &turso::Connection,
    db_path: &Path,
) -> Result<()> {
    let version = read_schema_version(connection).await?;
    if version != SCHEMA_VERSION {
        bail!(
            "Vector database {} has unsupported schema version {version} (expected {SCHEMA_VERSION}), regenerate it",
            db_path.display()
        );
    }
    Ok(())
}

/// Initialize a newly created vector DB schema, or validate an existing writable DB's version.
pub(super) async fn initialize_schema(
    connection: &turso::Connection,
    db_path: &Path,
) -> Result<()> {
    let version = read_schema_version(connection).await?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version != 0 {
        bail!(
            "Vector database {} has unsupported schema version {version} (expected {SCHEMA_VERSION}), regenerate it",
            db_path.display()
        );
    }
    connection
        .query("PRAGMA journal_mode = WAL", ())
        .await?
        .next()
        .await?;
    connection
        .execute_batch(
            r"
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

            CREATE TABLE IF NOT EXISTS chunks (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                path        TEXT NOT NULL REFERENCES indexed_documents(path) ON DELETE CASCADE,
                chunk_index INTEGER NOT NULL,
                heading     TEXT NOT NULL DEFAULT '',
                content     TEXT NOT NULL,
                char_start  INTEGER NOT NULL,
                char_end    INTEGER NOT NULL,
                embedding   BLOB NOT NULL,
                UNIQUE (path, chunk_index)
            );
            CREATE INDEX IF NOT EXISTS chunks_path_idx ON chunks(path);
            PRAGMA user_version = 1;
            ",
        )
        .await?;
    Ok(())
}

/// Encode a dense `f32` vector into the JSON array literal accepted by Turso's `vector32(...)`.
///
/// # Errors
///
/// Returns an error if the vector is empty or contains non-finite values.
pub(super) fn encode_vector_json(vector: &[f32]) -> Result<String> {
    ensure!(!vector.is_empty(), "Embedding vector cannot be empty");
    let mut out = String::with_capacity(vector.len().saturating_mul(10).saturating_add(2));
    out.push('[');
    for (index, value) in vector.iter().enumerate() {
        ensure!(
            value.is_finite(),
            "Embedding vector contains non-finite value"
        );
        if index > 0 {
            out.push(',');
        }
        let _ = write!(&mut out, "{value}");
    }
    out.push(']');
    Ok(out)
}
