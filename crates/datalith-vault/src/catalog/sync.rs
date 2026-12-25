use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use anyhow::{Context, Result, anyhow};
use notify::{RecursiveMode, Watcher};

use super::{CATALOG_WORKER_STACK_SIZE, CatalogEvent, CatalogInner, CatalogState};
use crate::DATALITH_DIR_NAME;
use crate::source::VaultSource;
use datalith_core::file_types::RegisteredFileTypes;

fn rebase_event_paths(event: &mut notify::Event, observed_root: &Path, logical_root: &Path) {
    for path in &mut event.paths {
        if let Ok(relative) = path.strip_prefix(observed_root) {
            *path = logical_root.join(relative);
        }
    }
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
        let snapshot = if let VaultSource::Provider(_, scan) = &inner.source {
            if let Ok(mut state) = inner.state.lock() {
                *state = CatalogState::Syncing;
            }
            Some(scan()?)
        } else {
            None
        };
        let initial = match &snapshot {
            Some(files) => files
                .keys()
                .filter(|path| file_types.is_tracked(path))
                .map(|path| root.join(path))
                .collect(),
            None => walk_tracked_files(&root, file_types)?,
        };
        let stored = pollster::block_on(inner.database.stored_paths())?;
        let removed = stored
            .into_iter()
            .filter(|path| !initial.contains(path))
            .collect::<Vec<_>>();
        let initial = initial.into_iter().collect::<Vec<_>>();
        let sync_result = pollster::block_on(inner.database.synchronize_snapshot(
            &removed,
            &initial,
            file_types,
            snapshot.as_ref(),
        ))?;

        let search = inner
            .search
            .lock()
            .map_err(|_| anyhow!("Failed to lock Vault Search Index"))?;
        if let Some(files) = &snapshot {
            let paths = sync_result
                .all
                .iter()
                .map(|path| path.strip_prefix(&root).map(Path::to_path_buf))
                .collect::<Result<Vec<_>, _>>()?;
            search.indexer.synchronize(&paths, Some(files))?;
        } else {
            search.indexer.synchronize(&sync_result.all, None)?;
        }
        drop(search);

        if matches!(&inner.source, VaultSource::Directory(_)) {
            let (notify_tx, notify_rx) = mpsc::channel();
            let observed_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
            let watched_root = observed_root.clone();
            let logical_root = root.to_path_buf();
            let mut watcher =
                notify::recommended_watcher(move |mut event: notify::Result<notify::Event>| {
                    if let Ok(event) = &mut event {
                        rebase_event_paths(event, &observed_root, &logical_root);
                    }
                    if let Err(error) = notify_tx.send(event) {
                        // Background task there can be no UI
                        eprintln!("Vault Catalog watcher stopped: {error}");
                    }
                })?;
            watcher.watch(&watched_root, RecursiveMode::Recursive)?;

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
        .stack_size(CATALOG_WORKER_STACK_SIZE)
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
