//! Writes generated files only when their content changes, so Xcode and Gradle see no new mtime
//! on an unchanged build. Each asset stands alone, so files are published one by one.
//!
//! Only this tool writes these files: `scripts/mobile/build-core.sh` runs it on its final output
//! directory and keeps its own ABI-coupled files under `<out>/core`. Xcode's build phase,
//! `XcodeGen`'s pre-generation command and Gradle may still target one output directory at once:
//! a run holds an exclusive lock on `<out>/.mobile-assets.lock` from its first write to its last
//! removal, and stages every file under a name of its own.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::Result;

/// The lock file of an output directory, beside the owned directories, never removed.
const LOCK: &str = ".mobile-assets.lock";

/// What one run generates under the output directory.
#[derive(Default)]
pub struct Outputs {
    /// Directories this tool owns entirely: a file there that it no longer generates is removed.
    pub owned_dirs: Vec<PathBuf>,
    /// Every generated file, relative to the output directory.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
    /// Exact files an older version generated outside the owned directories: removed if present.
    pub retired: Vec<PathBuf>,
}

impl Outputs {
    pub fn add(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.into(), bytes.into());
    }
}

/// A staging name no other run or write uses: process id and a counter.
fn staged_name(name: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!(".{name}.{}-{n}.mobile-assets", std::process::id())
}

/// Brings `out` in line with `outputs` and returns how many files it wrote or removed.
pub fn write(out: &Path, outputs: &Outputs) -> Result<usize> {
    fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let lock_path = out.join(LOCK);
    // Opening follows a symlink, so a planted one would be created or opened outside `out`.
    no_symlink_below(out, Path::new(LOCK))?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|e| format!("open {}: {e}", lock_path.display()))?;
    // An advisory lock the system releases when the process ends, even when it is killed.
    lock.lock()
        .map_err(|e| format!("lock {}: {e}", lock_path.display()))?;
    let changed = write_locked(out, outputs);
    drop(lock);
    changed
}

/// Refuses a path under `out` that goes through a symlink: the tool never writes or removes
/// files outside the directory it was given.
fn no_symlink_below(out: &Path, relative: &Path) -> Result<()> {
    let mut path = out.to_path_buf();
    for part in relative.components() {
        path.push(part);
        if path.is_symlink() {
            return Err(format!(
                "{} is a symlink; refusing to write through it",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Creates `path` with `bytes`, failing if anything (a file or a symlink, which `fs::write` would
/// follow) is already there. A partial file is removed.
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("create {}: {e}", path.display()))?;
    file.write_all(bytes).map_err(|e| {
        let _ = fs::remove_file(path);
        format!("write {}: {e}", path.display())
    })
}

fn write_locked(out: &Path, outputs: &Outputs) -> Result<usize> {
    let mut changed = 0_usize;
    for relative in outputs
        .files
        .keys()
        .chain(&outputs.owned_dirs)
        .chain(&outputs.retired)
    {
        no_symlink_below(out, relative)?;
    }
    for relative in &outputs.retired {
        let path = out.join(relative);
        if path.is_file() {
            fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
            changed = changed.saturating_add(1);
        }
    }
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
        let staged = parent.join(staged_name(&name.to_string_lossy()));
        // Created exclusively: a file or symlink already at this name is never written through.
        write_new(&staged, bytes)?;
        if let Err(e) = fs::rename(&staged, &path) {
            let _ = fs::remove_file(&staged);
            return Err(format!("replace {}: {e}", path.display()));
        }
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

    use super::{LOCK, Outputs, write, write_new};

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

    #[test]
    fn concurrent_runs_on_a_fresh_directory_all_succeed() {
        let dir = std::env::temp_dir().join(format!("mobile-assets-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut outputs = Outputs {
            owned_dirs: vec!["owned".into()],
            ..Outputs::default()
        };
        for n in 0..50 {
            outputs.add(format!("owned/{n}.txt"), format!("{n}"));
        }
        outputs.add("single.txt", "single");
        std::thread::scope(|scope| {
            // All four start before the first join.
            let runs: [_; 4] = std::array::from_fn(|_| scope.spawn(|| write(&dir, &outputs)));
            let changed: usize = runs
                .into_iter()
                .map(|run| run.join().unwrap().unwrap())
                .sum();
            // One run wrote everything; the others, serialised behind it, found nothing to do.
            assert_eq!(changed, 51);
        });
        let names: Vec<_> = fs::read_dir(dir.join("owned"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 50, "{names:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn never_writes_through_a_symlinked_lock_or_staging_file() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("mobile-assets-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let out = dir.join("out");
        fs::create_dir_all(&out).unwrap();
        let outside = dir.join("outside.txt");
        fs::write(&outside, "outside").unwrap();

        // A symlink at the lock path: the run refuses before opening it.
        symlink(&outside, out.join(LOCK)).unwrap();
        let mut outputs = Outputs::default();
        outputs.add("single.txt", "single");
        let error = write(&out, &outputs).unwrap_err();
        assert!(error.contains("symlink"), "{error}");
        assert!(!out.join("single.txt").exists());

        // A symlink at a staging path: exclusive creation fails instead of following it.
        let staged = out.join("staged");
        symlink(&outside, &staged).unwrap();
        assert!(write_new(&staged, b"staged").is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "outside");
        fs::remove_dir_all(&dir).unwrap();
    }
}
