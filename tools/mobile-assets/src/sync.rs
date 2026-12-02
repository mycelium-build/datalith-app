//! Writes generated files only when their content changes, so Xcode and Gradle see no new mtime
//! on an unchanged build (the same rule as `scripts/mobile/build-core.sh`'s `publish`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

/// What one run generates under the output directory.
#[derive(Default)]
pub struct Outputs {
    /// Directories this tool owns entirely: a file there that it no longer generates is removed.
    pub owned_dirs: Vec<PathBuf>,
    /// Every generated file, relative to the output directory.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
}

impl Outputs {
    pub fn add(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.into(), bytes.into());
    }
}

/// Brings `out` in line with `outputs` and returns how many files it wrote or removed.
pub fn write(out: &Path, outputs: &Outputs) -> Result<usize> {
    let mut changed = 0_usize;
    for (relative, bytes) in &outputs.files {
        let path = out.join(relative);
        if fs::read(&path).is_ok_and(|current| current == *bytes) {
            continue;
        }
        let parent = path
            .parent()
            .ok_or_else(|| format!("{} has no parent", path.display()))?;
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        let name = path
            .file_name()
            .ok_or_else(|| format!("{} has no file name", path.display()))?;
        // Written beside the target, then renamed over it: a reader never sees half a file.
        let staged = parent.join(format!(".{}.mobile-assets", name.to_string_lossy()));
        fs::write(&staged, bytes).map_err(|e| format!("write {}: {e}", staged.display()))?;
        fs::rename(&staged, &path).map_err(|e| format!("replace {}: {e}", path.display()))?;
        changed = changed.saturating_add(1);
    }
    for dir in &outputs.owned_dirs {
        remove_stale(out, &out.join(dir), &outputs.files, &mut changed)?;
    }
    Ok(changed)
}

fn remove_stale(
    out: &Path,
    dir: &Path,
    files: &BTreeMap<PathBuf, Vec<u8>>,
    changed: &mut usize,
) -> Result<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry
            .map_err(|e| format!("list {}: {e}", dir.display()))?
            .path();
        if path.is_dir() && !path.is_symlink() {
            remove_stale(out, &path, files, changed)?;
            if fs::read_dir(&path).is_ok_and(|mut rest| rest.next().is_none()) {
                fs::remove_dir(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
            }
            continue;
        }
        let relative = path.strip_prefix(out).unwrap_or(&path);
        if !files.contains_key(relative) {
            fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
            *changed = changed.saturating_add(1);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails by panicking")]

    use std::fs;
    use std::time::{Duration, SystemTime};

    use super::{Outputs, write};

    #[test]
    fn writes_changes_only_and_removes_stale_files() {
        let dir = std::env::temp_dir().join(format!("mobile-assets-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut outputs = Outputs {
            owned_dirs: vec!["owned".into()],
            ..Outputs::default()
        };
        outputs.add("owned/a/one.txt", "one");
        outputs.add("single.txt", "single");
        fs::create_dir_all(dir.join("owned/stale")).unwrap();
        fs::write(dir.join("owned/stale/old.txt"), "old").unwrap();
        fs::write(dir.join("other.txt"), "kept").unwrap();
        assert_eq!(write(&dir, &outputs).unwrap(), 3);
        assert!(!dir.join("owned/stale").exists());
        assert!(dir.join("other.txt").exists());

        let old = SystemTime::now()
            .checked_sub(Duration::from_secs(3600))
            .unwrap();
        let file = fs::File::options()
            .write(true)
            .open(dir.join("single.txt"))
            .unwrap();
        file.set_modified(old).unwrap();
        assert_eq!(write(&dir, &outputs).unwrap(), 0);
        let modified = fs::metadata(dir.join("single.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(modified, old);
        fs::remove_dir_all(&dir).unwrap();
    }
}
