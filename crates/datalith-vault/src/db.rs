//! Shared embedded Turso database lifecycle, connection pooling, and worker runners.

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow, bail, ensure};

/// Whether opening a vault failed because another process holds its database.
#[must_use]
pub fn is_database_in_use(error: &anyhow::Error) -> bool {
    // Turso 0.8 has no dedicated error for its file lock.
    matches!(
        error.downcast_ref::<turso::Error>(),
        Some(turso::Error::Error(message))
            if message.ends_with("File is locked by another process")
    )
}

/// Stack size for threads compiling or executing Turso SQL statements.
pub const WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;

/// SQLite/Turso lock wait timeout for concurrent readers and writers.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How [`LocalDb::open_or_create`] reacts when an existing database is corrupt
/// or has a different `PRAGMA user_version` than expected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaMismatchPolicy {
    /// Remove the database and its sidecars and recreate it from scratch.
    /// Used for fast regeneratable caches like `catalog.db`.
    Rebuild,
    /// Fail with an error so the caller can decide whether to regenerate.
    /// Used for expensive-to-rebuild stores like vector databases.
    Error,
}

/// Declarative schema definition passed to [`LocalDb::open_or_create`].
#[derive(Clone, Copy, Debug)]
pub struct SchemaSpec<'a> {
    pub version: i64,
    pub ddl: &'a str,
    pub on_mismatch: SchemaMismatchPolicy,
}

/// A connection checked out of a [`LocalDb`].
/// Reuses the parked connection while idle,
/// otherwise opens a fresh one on the same database
/// and parks it on drop if the slot is empty.
pub struct PooledConnection {
    parked: Arc<Mutex<Option<turso::Connection>>>,
    connection: turso::Connection,
}

impl Deref for PooledConnection {
    type Target = turso::Connection;

    fn deref(&self) -> &turso::Connection {
        &self.connection
    }
}

impl Drop for PooledConnection {
    fn drop(&mut self) {
        if let Ok(mut parked) = self.parked.lock()
            && parked.is_none()
        {
            *parked = Some(self.connection.clone());
        }
    }
}

/// Unified handle to one local embedded Turso database file.
///
/// Keeps a single `turso::Database` open (preserving its page cache)
/// with a 1-slot parked connection pool and identical connection setup for both reads and writes.
#[derive(Clone)]
pub struct LocalDb {
    connect_fresh: Arc<dyn Fn() -> Result<turso::Connection> + Send + Sync>,
    parked: Arc<Mutex<Option<turso::Connection>>>,
}

impl LocalDb {
    /// Open an existing local database and verify its `PRAGMA user_version`
    /// without creating files, changing `journal_mode`, or running DDL.
    ///
    /// # Errors
    ///
    /// Returns an error if the file does not exist, cannot be opened, or has a different version.
    pub async fn open_existing(db_path: &Path, expected_version: i64) -> Result<Self> {
        ensure!(
            db_path.is_file(),
            "Database {} does not exist",
            db_path.display()
        );
        let (database, connection) = open_raw(db_path).await?;
        let version = read_schema_version(&connection).await?;
        if version != expected_version {
            bail!(
                "Database {} has unsupported schema version {version} (expected {expected_version})",
                db_path.display()
            );
        }
        Ok(Self::from_parts(database, connection))
    }

    /// Open an existing local database or initialize a new one using `schema`.
    ///
    /// When the existing database already matches `schema.version`, no WAL pragma or DDL is run.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be created, the file cannot be opened,
    /// or a corrupt/mismatched database fails under [`SchemaMismatchPolicy::Error`].
    pub async fn open_or_create(db_path: &Path, schema: SchemaSpec<'_>) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create database directory {}", parent.display())
            })?;
        }

        let (mut database, mut connection) = match open_raw(db_path).await {
            Ok(pair) => pair,
            Err(error)
                if schema.on_mismatch == SchemaMismatchPolicy::Rebuild
                    && !is_database_in_use(&error) =>
            {
                recreate_raw(db_path).await?
            }
            Err(error) => return Err(error),
        };

        let version = read_schema_version(&connection).await?;
        if version == schema.version {
            return Ok(Self::from_parts(database, connection));
        }

        if version != 0 {
            match schema.on_mismatch {
                SchemaMismatchPolicy::Rebuild => {
                    drop(connection);
                    drop(database);
                    (database, connection) = recreate_raw(db_path).await?;
                }
                SchemaMismatchPolicy::Error => {
                    bail!(
                        "Database {} has unsupported schema version {version} (expected {})",
                        db_path.display(),
                        schema.version
                    );
                }
            }
        }

        initialize_new_database(&connection, schema).await?;
        Ok(Self::from_parts(database, connection))
    }

    fn from_parts(database: turso::Database, connection: turso::Connection) -> Self {
        Self {
            connect_fresh: Arc::new(move || Ok(database.connect()?)),
            parked: Arc::new(Mutex::new(Some(connection))),
        }
    }

    /// Check out the parked connection, or open and configure a fresh one if busy.
    ///
    /// # Errors
    ///
    /// Returns an error if opening or configuring a fresh connection fails.
    pub async fn connection(&self) -> Result<PooledConnection> {
        let parked = self
            .parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let connection = if let Some(connection) = parked {
            connection
        } else {
            let connection = (self.connect_fresh)()?;
            configure_connection(&connection).await?;
            connection
        };
        Ok(PooledConnection {
            parked: Arc::clone(&self.parked),
            connection,
        })
    }

    /// Run a read operation on a checked-out connection.
    ///
    /// # Errors
    ///
    /// Returns an error if acquiring a connection or running `work` fails.
    pub async fn read<T>(
        &self,
        work: impl AsyncFnOnce(&turso::Connection) -> Result<T>,
    ) -> Result<T> {
        let connection = self.connection().await?;
        work(&connection).await
    }

    /// Run a multi-query read inside a `BEGIN DEFERRED` snapshot transaction.
    ///
    /// # Errors
    ///
    /// Returns an error if acquiring a connection, starting the snapshot, or running `work` fails.
    pub async fn read_snapshot<T>(
        &self,
        work: impl AsyncFnOnce(&turso::Connection) -> Result<T>,
    ) -> Result<T> {
        let connection = self.connection().await?;
        connection.execute("BEGIN DEFERRED", ()).await?;
        let result = work(&connection).await;
        let _ = connection.execute("ROLLBACK", ()).await;
        result
    }

    /// Run an atomic write inside a `BEGIN IMMEDIATE` transaction,
    /// committing on `Ok` and rolling back on `Err`.
    ///
    /// # Errors
    ///
    /// Returns an error if acquiring a connection, starting/committing the transaction, or running `work` fails.
    pub async fn write<T>(
        &self,
        work: impl AsyncFnOnce(&turso::Connection) -> Result<T>,
    ) -> Result<T> {
        let connection = self.connection().await?;
        connection.execute("BEGIN IMMEDIATE", ()).await?;
        match work(&connection).await {
            Ok(value) => {
                connection.execute("COMMIT", ()).await?;
                Ok(value)
            }
            Err(error) => {
                if let Err(rollback_error) = connection.execute("ROLLBACK", ()).await {
                    eprintln!("Failed to roll back database transaction: {rollback_error}");
                }
                Err(error)
            }
        }
    }

    /// Run `PRAGMA wal_checkpoint(TRUNCATE)` on a checked-out connection.
    ///
    /// # Errors
    ///
    /// Returns an error if the checkpoint fails.
    pub async fn checkpoint(&self) -> Result<()> {
        let connection = self.connection().await?;
        let mut rows = connection
            .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
            .await?;
        let _ = rows.next().await?;
        Ok(())
    }
}

async fn open_raw(db_path: &Path) -> Result<(turso::Database, turso::Connection)> {
    let db_path_text = db_path
        .to_str()
        .ok_or_else(|| anyhow!("Database path is not UTF-8"))?;
    let database = turso::Builder::new_local(db_path_text)
        .build()
        .await
        .with_context(|| format!("Failed to open database {}", db_path.display()))?;
    let connection = database.connect()?;
    configure_connection(&connection).await?;
    Ok((database, connection))
}

async fn recreate_raw(db_path: &Path) -> Result<(turso::Database, turso::Connection)> {
    if let Err(error) = remove_db_files(db_path) {
        eprintln!(
            "Failed to remove stale database file {}: {error}",
            db_path.display()
        );
    }
    open_raw(db_path)
        .await
        .with_context(|| format!("Failed to rebuild database {}", db_path.display()))
}

async fn configure_connection(connection: &turso::Connection) -> Result<()> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.execute("PRAGMA foreign_keys = ON", ()).await?;
    connection
        .execute("PRAGMA synchronous = NORMAL", ())
        .await?;
    Ok(())
}

async fn initialize_new_database(
    connection: &turso::Connection,
    schema: SchemaSpec<'_>,
) -> Result<()> {
    connection
        .query("PRAGMA journal_mode = WAL", ())
        .await?
        .next()
        .await?;
    connection.execute_batch(schema.ddl).await?;
    connection
        .execute_batch(&format!("PRAGMA user_version = {};", schema.version))
        .await?;
    Ok(())
}

/// Read SQLite/Turso's `PRAGMA user_version` without mutating the database.
async fn read_schema_version(connection: &turso::Connection) -> Result<i64> {
    let mut rows = connection.query("PRAGMA user_version", ()).await?;
    Ok(rows
        .next()
        .await?
        .map(|row| row.get::<i64>(0))
        .transpose()?
        .unwrap_or_default())
}

/// Identity stamp of a database file on disk, used to detect atomic file swaps or deletions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    modified: Option<SystemTime>,
    #[cfg(not(unix))]
    len: u64,
}

impl FileIdentity {
    /// Inspect `path`, returning `None` if it does not exist or cannot be stat'd.
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            Some(Self {
                dev: meta.dev(),
                ino: meta.ino(),
            })
        }
        #[cfg(not(unix))]
        {
            Some(Self {
                modified: meta.modified().ok(),
                len: meta.len(),
            })
        }
    }
}

/// Remove a database file and its `-wal` / `-shm` sidecars if present.
///
/// # Errors
///
/// Returns an error if any existing file cannot be removed.
pub fn remove_db_files(db_path: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let candidate = sidecar_path(db_path, suffix);
        if let Err(error) = fs::remove_file(&candidate)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error).with_context(|| {
                format!("Failed to remove database file {}", candidate.display())
            });
        }
    }
    Ok(())
}

/// Best-effort removal of `-wal` / `-shm` sidecars next to `db_path`.
pub fn remove_sidecars(db_path: &Path) {
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(sidecar_path(db_path, suffix));
    }
}

/// Total on-disk size in bytes of `db_path` plus any `-wal` / `-shm` sidecars.
#[must_use]
pub fn db_disk_size(db_path: &Path) -> u64 {
    let mut total: u64 = 0;
    for suffix in ["", "-wal", "-shm"] {
        if let Ok(meta) = fs::metadata(sidecar_path(db_path, suffix)) {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Run Turso work on a dedicated 8 MiB stack thread (headroom for Turso's recursive SQL compiler).
///
/// # Errors
///
/// Returns an error if the thread cannot be spawned or panics.
pub fn run_blocking<T>(label: &str, work: impl FnOnce() -> T + Send + 'static) -> Result<T>
where
    T: Send + 'static,
{
    std::thread::Builder::new()
        .name(format!("vault-db-{label}"))
        .stack_size(WORKER_STACK_SIZE)
        .spawn(work)
        .with_context(|| format!("Failed to start database worker thread ({label})"))?
        .join()
        .map_err(|_| anyhow!("Database worker thread ({label}) panicked"))
}

/// Run scoped Turso work on an 8 MiB stack thread, allowing borrowed closures and state.
///
/// # Errors
///
/// Returns an error if the thread cannot be spawned or panics.
pub fn run_scoped<T, F>(label: &str, work: F) -> Result<T>
where
    T: Send,
    F: FnOnce() -> T + Send,
{
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name(format!("vault-db-{label}"))
            .stack_size(WORKER_STACK_SIZE)
            .spawn_scoped(scope, work)
            .with_context(|| format!("Failed to start database worker thread ({label})"))?
            .join()
            .map_err(|_| anyhow!("Database worker thread ({label}) panicked"))
    })
}

/// Suppress unused-import warnings on Unix where `SystemTime` is only needed on non-Unix targets.
const _: Option<SystemTime> = None;

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_DDL: &str =
        "CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);";

    fn temp_db_path(label: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "datalith-localdb-{label}-{:032x}",
            rand::random::<u128>()
        ));
        let path = dir.join("test.db");
        (dir, path)
    }

    #[test]
    fn open_write_rollback_and_read_snapshot() {
        let (dir, path) = temp_db_path("lifecycle");
        let spec = SchemaSpec {
            version: 1,
            ddl: TEST_DDL,
            on_mismatch: SchemaMismatchPolicy::Error,
        };

        // Missing file fails `open_existing` without creating the file or parent dir.
        assert!(pollster::block_on(LocalDb::open_existing(&path, 1)).is_err());
        assert!(!path.exists());

        let db = pollster::block_on(LocalDb::open_or_create(&path, spec)).unwrap();
        pollster::block_on(db.write(async |conn| {
            conn.execute("INSERT INTO items (id, name) VALUES (1, 'alpha')", ())
                .await?;
            Ok(())
        }))
        .unwrap();

        // Failing write rolls back cleanly.
        let failed: Result<()> = pollster::block_on(db.write(async |conn| {
            conn.execute("INSERT INTO items (id, name) VALUES (2, 'beta')", ())
                .await?;
            bail!("abort write")
        }));
        assert!(failed.is_err());

        // Warm reopen via `open_existing` sees only the committed row.
        let reopened = pollster::block_on(LocalDb::open_existing(&path, 1)).unwrap();
        let count: i64 = pollster::block_on(reopened.read_snapshot(async |conn| {
            let mut rows = conn.query("SELECT count(*) FROM items", ()).await?;
            Ok(rows.next().await?.unwrap().get::<i64>(0)?)
        }))
        .unwrap();
        assert_eq!(count, 1);

        drop(reopened);
        drop(db);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn schema_mismatch_respects_error_and_rebuild_policies() {
        let (dir, path) = temp_db_path("mismatch");
        let v1 = SchemaSpec {
            version: 1,
            ddl: TEST_DDL,
            on_mismatch: SchemaMismatchPolicy::Error,
        };
        let db = pollster::block_on(LocalDb::open_or_create(&path, v1)).unwrap();
        pollster::block_on(db.write(async |conn| {
            conn.execute("INSERT INTO items (id, name) VALUES (1, 'keep')", ())
                .await?;
            Ok(())
        }))
        .unwrap();
        drop(db);

        // `Error` policy rejects mismatched version and keeps the file intact.
        let v2_error = SchemaSpec {
            version: 2,
            ddl: TEST_DDL,
            on_mismatch: SchemaMismatchPolicy::Error,
        };
        assert!(pollster::block_on(LocalDb::open_or_create(&path, v2_error)).is_err());
        assert!(pollster::block_on(LocalDb::open_existing(&path, 1)).is_ok());

        // `Rebuild` policy drops the stale file and recreates at the new version.
        let v2_rebuild = SchemaSpec {
            version: 2,
            ddl: TEST_DDL,
            on_mismatch: SchemaMismatchPolicy::Rebuild,
        };
        let rebuilt = pollster::block_on(LocalDb::open_or_create(&path, v2_rebuild)).unwrap();
        let count: i64 = pollster::block_on(rebuilt.read(async |conn| {
            let mut rows = conn.query("SELECT count(*) FROM items", ()).await?;
            Ok(rows.next().await?.unwrap().get::<i64>(0)?)
        }))
        .unwrap();
        assert_eq!(count, 0);
        drop(rebuilt);
        assert!(pollster::block_on(LocalDb::open_existing(&path, 2)).is_ok());

        let _ = fs::remove_dir_all(dir);
    }
}
