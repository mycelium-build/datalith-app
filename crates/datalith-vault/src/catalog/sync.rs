use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use anyhow::{Context, Result, anyhow};
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};

use super::{CatalogEvent, CatalogInner, CatalogState};
use crate::DATALITH_DIR_NAME;
use crate::db::WORKER_STACK_SIZE;
use crate::source::VaultSource;
use datalith_core::file_types::RegisteredFileTypes;

fn rebase_event_paths(event: &mut notify::Event, observed_root: &Path, logical_root: &Path) {
    for path in &mut event.paths {
        if let Ok(relative) = path.strip_prefix(observed_root) {
            *path = logical_root.join(relative);
        }
    }
}

fn observe(
    root: &Path,
) -> notify::Result<(
    RecommendedWatcher,
    mpsc::Receiver<notify::Result<notify::Event>>,
)> {
    let (notify_tx, notify_rx) = mpsc::channel();
    let observed_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let watched_root = observed_root.clone();
    let logical_root = root.to_path_buf();
    // Opening a directory during reconciliation must not queue another walk.
    let config =
        Config::default().with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE);
    let mut watcher = RecommendedWatcher::new(
        move |mut event: notify::Result<notify::Event>| {
            if let Ok(event) = &mut event {
                rebase_event_paths(event, &observed_root, &logical_root);
            }
            if let Err(error) = notify_tx.send(event) {
                // Background task there can be no UI
                eprintln!("Vault Catalog watcher stopped: {error}");
            }
        },
        config,
    )?;
    watcher.watch(&watched_root, RecursiveMode::Recursive)?;
    Ok((watcher, notify_rx))
}

pub(super) fn sync_on_background_thread(
    inner: &Arc<CatalogInner>,
    file_types: &RegisteredFileTypes,
) {
    let result = (|| -> Result<()> {
        let _reconcile_guard = inner
            .reconcile_lock
            .lock()
            .map_err(|_| anyhow!("Failed to lock Vault Catalog reconciler"))?;
        let root = inner.source.root();
        // Queue changes from before the walk until both indexes have committed.
        let observation =
            matches!(&inner.source, VaultSource::Directory(_)).then(|| observe(&root));

        let initial = walk_tracked_files(&root, file_types)?;
        let stored = pollster::block_on(inner.database.stored_paths())?;
        let removed = stored
            .into_iter()
            .filter(|path| !initial.contains(path))
            .collect::<Vec<_>>();
        let initial = initial.into_iter().collect::<Vec<_>>();
        let sync_result =
            pollster::block_on(inner.database.synchronize(&removed, &initial, file_types))?;

        let search = inner
            .search
            .lock()
            .map_err(|_| anyhow!("Failed to lock Vault Search Index"))?;
        search.indexer.synchronize(&sync_result.all)?;
        drop(search);

        // Even when watching fails, keep the initial catalog and search usable.
        if let Some((watcher, notify_rx)) = observation.transpose()? {
            if let Ok(mut guard) = inner.watcher.lock() {
                *guard = Some(watcher);
            }

            spawn_reconciler(inner, notify_rx)?;
        }

        publish_event(inner, sync_result.all, true);

        if let Ok(mut state) = inner.state.lock() {
            *state = CatalogState::Ready;
        }
        Ok(())
    })();

    if let Err(e) = result {
        eprintln!("Catalog sync failed: {e}");
        if let Ok(mut state) = inner.state.lock() {
            *state = CatalogState::Failed;
        }
        publish_event(inner, Vec::new(), false);
    }
}

fn spawn_reconciler(
    inner: &Arc<CatalogInner>,
    receiver: mpsc::Receiver<notify::Result<notify::Event>>,
) -> Result<()> {
    let weak = Arc::downgrade(inner);
    std::thread::Builder::new()
        .name("vault-catalog-reconciler".into())
        .stack_size(WORKER_STACK_SIZE)
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                let Some(inner) = weak.upgrade() else { break };
                let Ok(event) = event else { continue };
                let mut event_paths = event.paths;
                while let Ok(next) = receiver.try_recv() {
                    if let Ok(next) = next {
                        event_paths.extend(next.paths);
                    }
                }
                reconcile_paths(&inner, event_paths);
            }
        })
        .context("Failed to start Vault Catalog reconciler")?;
    Ok(())
}

pub(super) fn reconcile_paths(inner: &CatalogInner, event_paths: Vec<PathBuf>) {
    let Ok(_reconcile_guard) = inner.reconcile_lock.lock() else {
        return;
    };
    let mut changed = BTreeSet::new();
    let mut removed = BTreeSet::new();
    let root = inner.source.root();
    let Ok(known) = pollster::block_on(inner.database.stored_paths()) else {
        return;
    };
    let known = known.into_iter().collect::<BTreeSet<_>>();

    for path in event_paths {
        if !path.starts_with(&root) || path.starts_with(root.join(DATALITH_DIR_NAME)) {
            continue;
        }
        if path.is_dir() {
            let Ok(current) = walk_tracked_files(&path, &inner.file_types) else {
                continue;
            };
            changed.extend(current.iter().cloned());
            removed.extend(
                known
                    .iter()
                    .filter(|known_path| {
                        known_path.starts_with(&path) && !current.contains(*known_path)
                    })
                    .cloned(),
            );
        } else if path.is_file() && inner.file_types.is_tracked(&path) {
            changed.insert(path);
        } else {
            removed.extend(
                known
                    .iter()
                    .filter(|known_path| **known_path == path || known_path.starts_with(&path))
                    .cloned(),
            );
        }
    }
    changed.retain(|path| !removed.contains(path));
    if changed.is_empty() && removed.is_empty() {
        return;
    }

    let changed = changed.into_iter().collect::<Vec<_>>();
    let removed = removed.into_iter().collect::<Vec<_>>();
    let Ok(sync_result) = pollster::block_on(inner.database.synchronize(
        &removed,
        &changed,
        &inner.file_types,
    )) else {
        return;
    };
    // `sync_result.changed` contains only files whose content changed;
    // unchanged files are not rewritten, reindexed, or re-published.
    // A reported path that is absent from `sync_result.all` was not synchronized at all
    // (deleted mid-sync or unreadable) and must be dropped from the derived representations too.
    let synchronized_set = sync_result.all.iter().collect::<BTreeSet<_>>();
    let omitted = changed
        .iter()
        .filter(|path| !synchronized_set.contains(path))
        .cloned()
        .collect::<Vec<_>>();
    let mut removed_from_derived = removed;
    removed_from_derived.extend(omitted);
    let structure_changed = sync_result.all.iter().any(|path| !known.contains(path))
        || removed_from_derived.iter().any(|path| known.contains(path));
    if let Ok(search) = inner.search.lock() {
        let search = search;
        if let Err(error) = search
            .indexer
            .apply(&removed_from_derived, &sync_result.changed)
        {
            // Background task there can be no UI
            eprintln!("Failed to update Vault Search Index: {error}");
        }
    }
    let mut paths = removed_from_derived;
    paths.extend(sync_result.changed);
    publish_event(inner, paths, structure_changed);
}

fn publish_event(inner: &CatalogInner, mut paths: Vec<PathBuf>, structure_changed: bool) {
    if paths.is_empty() {
        return;
    }
    paths.sort();
    paths.dedup();
    let event = CatalogEvent {
        paths,
        structure_changed,
    };
    if let Ok(mut subscribers) = inner.subscribers.lock() {
        subscribers.retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }
}

fn walk_tracked_files(root: &Path, file_types: &RegisteredFileTypes) -> Result<BTreeSet<PathBuf>> {
    let source = VaultSource::for_root(root)
        .with_context(|| format!("Failed to open Vault source: {}", root.display()))?;
    Ok(source
        .paths()?
        .into_iter()
        .filter(|path| file_types.is_tracked(path))
        .collect())
}

#[cfg(target_os = "linux")]
#[test]
fn reading_a_watched_directory_does_not_trigger_reconciliation() {
    let root = std::env::temp_dir().join(format!("datalith-inotify-{}", rand::random::<u64>()));
    std::fs::create_dir(&root).unwrap();
    let (watcher, events) = observe(&root).unwrap();

    // inotify delivers events in order. The creation must be first, even after a walk.
    drop(std::fs::read_dir(&root).unwrap());
    let note = root.join("Arrival.md");
    std::fs::write(&note, "new note").unwrap();
    let event = events
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    drop(watcher);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(event.paths, vec![note]);
}
