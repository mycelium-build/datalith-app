//! The steps between opening a vault and using it, with their counts.
//!
//! Shown so the user knows what the wait is for: the vault's files come down from the cloud
//! (iCloud Drive keeps some only in the cloud), then the vault is indexed. Nothing shows once the
//! vault is ready.
//!
//! The host says which files are not local yet (`Platform::download`), and starts fetching them
//! all at once: a read of each would block on its own download, one file at a time. The catalog
//! opens once they are local, so it reads only local files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use datalith_core::file_types::RegisteredFileTypes;

use crate::platform::Platform;
use crate::strings::{self, TextId};

listed_enum! {
/// The step a vault being opened is at (a closed kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum VaultLoadStep {
    /// Files of the vault come down from the cloud.
    Downloading,
    /// The vault's files are read into its catalog and search index.
    Indexing,
}
}

/// The status line of a vault being opened: `text` says the step and its counts; `done` of `total`
/// for a progress bar, `total` zero when unknown yet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct VaultLoading {
    pub step: VaultLoadStep,
    pub text: String,
    pub done: u32,
    pub total: u32,
}

/// Where a step stands, as the index checks report it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadProgress {
    pub step: VaultLoadStep,
    pub done: u32,
    pub total: u32,
}

impl LoadProgress {
    #[must_use]
    pub fn view(self, locale: &str) -> VaultLoading {
        let (id, counted) = match self.step {
            VaultLoadStep::Downloading => (TextId::VaultDownloading, TextId::VaultDownloadingCount),
            VaultLoadStep::Indexing => (TextId::SearchIndexing, TextId::VaultIndexingCount),
        };
        let text = if self.total == 0 {
            strings::text(id, locale).to_owned()
        } else {
            strings::format(
                counted,
                locale,
                &[
                    ("done", &self.done.to_string()),
                    ("total", &self.total.to_string()),
                ],
            )
        };
        VaultLoading {
            step: self.step,
            text,
            done: self.done,
            total: self.total,
        }
    }
}

/// What the open job tells the index checks, which run on another lane while it works.
#[derive(Debug, Default)]
pub struct LoadTrack {
    session: u64,
    /// The download of `session`'s files: done, total.
    downloading: Option<(u32, u32)>,
    /// When `session`'s catalog started its first sync; taken when its end is logged.
    indexing_since: Option<Instant>,
}

pub type Loading = Arc<Mutex<LoadTrack>>;

fn track(loading: &Loading) -> std::sync::MutexGuard<'_, LoadTrack> {
    loading.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The open job of `session` downloads: `done` of `total` files are local.
pub fn downloading(loading: &Loading, session: u64, done: u32, total: u32) {
    let mut track = track(loading);
    track.session = session;
    track.downloading = Some((done, total));
}

/// The catalog of `session` started its first sync.
pub fn indexing(loading: &Loading, session: u64) {
    let mut track = track(loading);
    track.session = session;
    track.downloading = None;
    track.indexing_since = Some(Instant::now());
}

/// Where the download of `session` stands, while its open job runs.
#[must_use]
pub fn download_progress(loading: &Loading, session: u64) -> Option<LoadProgress> {
    let track = track(loading);
    track
        .downloading
        .filter(|_| track.session == session)
        .map(|(done, total)| LoadProgress {
            step: VaultLoadStep::Downloading,
            done,
            total,
        })
}

/// How long the first sync of `session` took, once: the first call after it ended.
#[must_use]
pub fn indexed_after(loading: &Loading, session: u64) -> Option<Duration> {
    let mut track = track(loading);
    if track.session != session {
        return None;
    }
    track.indexing_since.take().map(|since| since.elapsed())
}

/// How often the host is asked again which files are still not local.
pub const DOWNLOAD_POLL: Duration = Duration::from_millis(250);
/// How long the download may make no progress (offline, out of space) before the vault opens
/// anyway, with the files it has.
pub const DOWNLOAD_STALL: Duration = Duration::from_secs(60);

/// The suffix iCloud gives the hidden placeholder of a file it keeps only in the cloud, on systems
/// that do not use dataless files: `Note.md` stands as `.Note.md.icloud`.
const PLACEHOLDER: &str = ".icloud";

/// Every file of the vault the catalog tracks, as absolute paths.
///
/// Placeholders count under the name of the file they stand for. Hidden folders (the vault's own `.datalith`) and links are skipped, as
/// the catalog skips them.
#[must_use]
pub fn tracked_files(root: &Path, file_types: &RegisteredFileTypes) -> Vec<String> {
    let mut out = Vec::new();
    collect(root, file_types, &mut out);
    out
}

fn collect(dir: &Path, file_types: &RegisteredFileTypes, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path: PathBuf = if let Some(real) = name
            .strip_prefix('.')
            .and_then(|rest| rest.strip_suffix(PLACEHOLDER))
            .filter(|real| !real.is_empty() && kind.is_file())
        {
            dir.join(real)
        } else if name.starts_with('.') || kind.is_symlink() {
            continue;
        } else if kind.is_dir() {
            collect(&entry.path(), file_types, out);
            continue;
        } else {
            entry.path()
        };
        if file_types.is_tracked(&path) {
            out.push(path.to_string_lossy().into_owned());
        }
    }
}

/// Asks the host to fetch the vault's files that are not local and waits for them.
///
/// Reports `done` of `total` as they arrive. Returns at once when every file is local; gives up when the
/// download stalls for [`DOWNLOAD_STALL`] (the catalog then reads what it can).
pub fn await_local(
    platform: &dyn Platform,
    root: &Path,
    file_types: &RegisteredFileTypes,
    poll: Duration,
    report: &mut dyn FnMut(u32, u32),
) {
    let started = Instant::now();
    let files = tracked_files(root, file_types);
    let tracked = files.len();
    let mut pending = platform.download(files);
    if pending.is_empty() {
        platform.log(format!(
            "download: none needed, {tracked} files local, checked in {} ms",
            started.elapsed().as_millis()
        ));
        return;
    }
    let total = u32::try_from(pending.len()).unwrap_or(u32::MAX);
    platform.log(format!(
        "download: {total} of {tracked} files not local, fetching"
    ));
    let mut progressed = Instant::now();
    loop {
        let left = u32::try_from(pending.len()).unwrap_or(u32::MAX);
        report(total.saturating_sub(left), total);
        if pending.is_empty() {
            platform.log(format!(
                "download: {total} files local in {} ms",
                started.elapsed().as_millis()
            ));
            return;
        }
        if progressed.elapsed() >= DOWNLOAD_STALL {
            platform.log(format!(
                "download: stalled at {}/{total} after {} ms, opening with the local files",
                total.saturating_sub(left),
                started.elapsed().as_millis()
            ));
            return;
        }
        std::thread::sleep(poll);
        let before = pending.len();
        let next = platform.download(pending);
        if next.len() < before {
            progressed = Instant::now();
        }
        pending = next;
    }
}

#[cfg(test)]
#[allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]
mod tests {
    use super::*;

    #[test]
    fn placeholders_count_as_the_files_they_stand_for() -> Result<(), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        std::fs::create_dir_all(root.join("Folder"))?;
        std::fs::create_dir_all(root.join(".datalith"))?;
        std::fs::write(root.join("Local.md"), "here")?;
        std::fs::write(root.join(".A.md.icloud"), "")?;
        std::fs::write(root.join("Folder/.B.md.icloud"), "")?;
        std::fs::write(root.join(".hidden.md"), "")?;
        std::fs::write(root.join(".datalith/.C.md.icloud"), "")?;
        let types = datalith_core::file_types::registered_file_types();
        let mut files = tracked_files(&root, &types);
        files.sort();
        let at = |name: &str| root.join(name).to_string_lossy().into_owned();
        assert_eq!(files, [at("A.md"), at("Folder/B.md"), at("Local.md")]);
        Ok(())
    }

    #[test]
    fn steps_read_with_their_counts() {
        let line = |step, done, total| LoadProgress { step, done, total }.view("en").text;
        assert_eq!(
            line(VaultLoadStep::Downloading, 3, 40),
            "Downloading from iCloud Drive… 3/40"
        );
        assert_eq!(line(VaultLoadStep::Indexing, 0, 0), "Indexing your vault…");
        assert_eq!(
            line(VaultLoadStep::Indexing, 12, 40),
            "Indexing your vault… 12/40"
        );
    }
}
