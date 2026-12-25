//! Keep the retry journal on this device. A failed restore moves only its
//! payload and the original relative path into the phone backup.
use super::{
    journal::{Cursor, Manifest, RecoveryCopy},
    unavailable,
};
use crate::{VaultError, documentation::DATA_DIR, storage::validate};
use datalith_vault::file_ops;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Copies {
    pub undo: PathBuf,
    pub recovery: PathBuf,
}

fn directories(dir: &Path) -> Result<Vec<PathBuf>, VaultError> {
    let mut paths = Vec::new();
    if dir.try_exists().map_err(unavailable)? {
        for entry in fs::read_dir(dir).map_err(unavailable)? {
            let entry = entry.map_err(unavailable)?;
            if entry.file_type().map_err(unavailable)?.is_dir() {
                paths.push(entry.path());
            }
        }
    }
    Ok(paths)
}

pub(super) fn record(dir: &Path, source: &Path) -> Result<PathBuf, VaultError> {
    Ok(dir.join(source.file_name().ok_or(VaultError::Unavailable)?))
}

fn original(record: &Path) -> Result<String, VaultError> {
    let (_, path, _): Manifest =
        serde_json::from_slice(&fs::read(record.join(".manifest")).map_err(unavailable)?)
            .map_err(unavailable)?;
    validate(&path)?;
    Ok(path)
}

fn publish(source: &Path, destination: &Path, path: &str) -> Result<(), VaultError> {
    let target = destination.join(path);
    let name = destination.join(".original");
    if name.try_exists().map_err(unavailable)? {
        if fs::read_to_string(&name).map_err(unavailable)? != path {
            return Err(VaultError::Conflict);
        }
    } else {
        file_ops::write_atomic(&name, path.as_bytes()).map_err(unavailable)?;
    }
    let payload = source.join(path);
    if payload.try_exists().map_err(unavailable)? {
        move_once(&payload, &target, &source.join(".retired"))?;
    } else if !target.try_exists().map_err(unavailable)? {
        return Err(VaultError::Unavailable);
    }
    Ok(())
}

fn move_once(source: &Path, target: &Path, retired: &Path) -> Result<(), VaultError> {
    if !target.try_exists().map_err(unavailable)? {
        fs::create_dir_all(target.parent().ok_or(VaultError::Unavailable)?).map_err(unavailable)?;
        return fs::rename(source, target).map_err(unavailable);
    }
    if !identical(source, target).map_err(unavailable)? {
        return Err(VaultError::Conflict);
    }
    // A kill during recursive cleanup must never leave a partial duplicate
    // where it would be mistaken for a different version on the next launch.
    if retired.try_exists().map_err(unavailable)? {
        fs::remove_dir_all(retired).map_err(unavailable)?;
    }
    fs::create_dir(retired).map_err(unavailable)?;
    fs::rename(source, retired.join("duplicate")).map_err(unavailable)?;
    let _ = fs::remove_dir_all(retired);
    Ok(())
}

pub fn migrate_all() {
    if let Some(data) = DATA_DIR.get().filter(|dir| dir.is_absolute())
        && let Ok(roots) = directories(&data.join("mobile-vaults"))
    {
        for root in roots {
            // A busy or unavailable vault retries independently on open/export.
            let _ = migrate(&root);
        }
    }
}

pub fn migrate(root: &Path) -> Result<(), VaultError> {
    let legacy = root.join(".datalith");
    let copies = Copies::new(root)?;
    let pending = copies.undo.join("failed");
    if !legacy.join("deleted").try_exists().map_err(unavailable)?
        && !legacy.join("recovery").try_exists().map_err(unavailable)?
        && !pending.try_exists().map_err(unavailable)?
    {
        return Ok(());
    }
    fs::create_dir_all(root).map_err(unavailable)?;
    let lock = fs::File::create(root.join("operations.lock")).map_err(unavailable)?;
    lock.try_lock().map_err(unavailable)?;
    copies.finish_failed()?;
    for group in ["deleted", "recovery"] {
        let old = legacy.join(group);
        let new = copies.undo.join(".datalith").join(group);
        for source in directories(&old)? {
            let target = record(&new, &source)?;
            if group == "recovery" && attempted(&source)? {
                publish(
                    &source,
                    &record(&copies.recovery, &source)?,
                    &original(&source)?,
                )?;
            }
            move_once(&source, &target, &legacy.join("retired-copy"))?;
        }
        let _ = fs::remove_dir(old);
    }
    Ok(())
}

// The old app protected the whole stack. Without evidence of an attempt,
// keep even expired copies exportable locally, never in the phone backup.
fn attempted(source: &Path) -> Result<bool, VaultError> {
    let cursor = source.join(".cursor");
    if !cursor.try_exists().map_err(unavailable)? {
        return Ok(false);
    }
    let (_, _, attempts, _): Cursor =
        serde_json::from_slice(&fs::read(cursor).map_err(unavailable)?).map_err(unavailable)?;
    Ok(attempts > 0)
}

fn identical(a: &Path, b: &Path) -> std::io::Result<bool> {
    let left = a.symlink_metadata()?.file_type();
    if left != b.symlink_metadata()?.file_type() {
        return Ok(false);
    }
    if left.is_file() {
        use std::io::{BufReader, Read};
        let mut left = BufReader::new(fs::File::open(a)?).bytes();
        let mut right = BufReader::new(fs::File::open(b)?).bytes();
        loop {
            let byte = left.next().transpose()?;
            if byte != right.next().transpose()? {
                return Ok(false);
            }
            if byte.is_none() {
                return Ok(true);
            }
        }
    }
    if !left.is_dir() || fs::read_dir(a)?.count() != fs::read_dir(b)?.count() {
        return Ok(false);
    }
    for entry in fs::read_dir(a)? {
        let entry = entry?;
        if !identical(&entry.path(), &b.join(entry.file_name()))? {
            return Ok(false);
        }
    }
    Ok(true)
}

impl Copies {
    pub fn new(root: &Path) -> Result<Self, VaultError> {
        let data = DATA_DIR.get().ok_or(VaultError::Unavailable)?;
        Ok(Self {
            undo: record(&data.join("mobile-undo"), root)?,
            recovery: record(&data.join("mobile-recovery"), root)?,
        })
    }

    pub fn failed(&self, id: &str) -> Result<(), VaultError> {
        file_ops::write_atomic(&self.undo.join("failed"), id.as_bytes()).map_err(unavailable)?;
        self.finish_failed()
    }

    pub fn finish_failed(&self) -> Result<(), VaultError> {
        let pending = self.undo.join("failed");
        if pending.try_exists().map_err(unavailable)? {
            let id = fs::read_to_string(&pending).map_err(unavailable)?;
            validate(&id)?;
            if id.contains('/') {
                return Err(VaultError::Unavailable);
            }
            let source = self.undo.join(".datalith/recovery").join(&id);
            publish(&source, &self.recovery.join(id), &original(&source)?)?;
            fs::remove_file(pending).map_err(unavailable)?;
        }
        Ok(())
    }

    pub fn list(&self, include_undo: bool) -> Result<Vec<RecoveryCopy>, VaultError> {
        let mut copies = Vec::new();
        for folder in directories(&self.recovery)? {
            let name = folder.join(".original");
            if name.try_exists().map_err(unavailable)? {
                let path = fs::read_to_string(name).map_err(unavailable)?;
                validate(&path)?;
                if folder.join(&path).try_exists().map_err(unavailable)? {
                    copies.push(copy(&folder, path, true)?);
                }
            }
        }
        for group in ["recovery", "deleted"] {
            let protected = group == "recovery";
            if !protected && !include_undo {
                continue;
            }
            for folder in directories(&self.undo.join(".datalith").join(group))? {
                if !protected && !folder.join(".cursor").try_exists().map_err(unavailable)? {
                    continue;
                }
                let path = original(&folder)?;
                if !record(&self.recovery, &folder)?
                    .join(&path)
                    .try_exists()
                    .map_err(unavailable)?
                {
                    copies.push(copy(&folder, path, protected)?);
                }
            }
        }
        Ok(copies)
    }
}

fn copy(
    folder: &Path,
    original_path: String,
    in_recovery: bool,
) -> Result<RecoveryCopy, VaultError> {
    let backup_path = folder
        .join(&original_path)
        .to_str()
        .ok_or(VaultError::Unavailable)?
        .to_owned();
    Ok(RecoveryCopy {
        original_path,
        backup_path,
        in_recovery,
    })
}
