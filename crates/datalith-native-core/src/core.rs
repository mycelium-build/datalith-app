//! The state, the pure `update` and the slices last delivered: what the runtime and the
//! `TestShell` share, so both deliver exactly the same updates.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use datalith_vault::{CatalogState, VaultCatalog};

use crate::loading;
use crate::platform::Platform;
use crate::prefs;
use crate::update::{Event, Job, JobResult, Outbox, State, update};
use crate::vault::{self, Opened, SessionSlot, UndoStore, VaultRef};
use crate::view::{AppConfig, Update};

pub struct Core {
    state: State,
    /// What the shell holds: the slices of every update delivered so far, or the initial state
    /// before the first one.
    delivered: Update,
    /// Whether the first, full update went out.
    introduced: bool,
}

impl Core {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let state = State::new(config);
        let delivered = state.snapshot();
        Self {
            state,
            delivered,
            introduced: false,
        }
    }

    #[must_use]
    pub const fn state(&self) -> &State {
        &self.state
    }

    pub fn handle(&mut self, event: Event) -> Outbox {
        let mut out = Outbox::default();
        update(&mut self.state, event, &mut out);
        out
    }

    /// The slices that changed since the last call, or `None` when none did. Nothing goes out
    /// before `AppStarted`; the first update after it carries every slice, so a shell can build
    /// its store from the sink alone.
    pub fn take_update(&mut self) -> Option<Update> {
        if !self.state.started() {
            return None;
        }
        let current = self.state.snapshot();
        if !self.introduced {
            self.introduced = true;
            self.delivered.clone_from(&current);
            return Some(current);
        }
        let mut changed = Update::default();
        if current.shell != self.delivered.shell {
            changed.shell.clone_from(&current.shell);
        }
        if current.sidebar != self.delivered.sidebar {
            changed.sidebar.clone_from(&current.sidebar);
        }
        if current.document != self.delivered.document {
            changed.document.clone_from(&current.document);
        }
        if current.bars != self.delivered.bars {
            changed.bars.clone_from(&current.bars);
        }
        if current.keyboard != self.delivered.keyboard {
            changed.keyboard.clone_from(&current.keyboard);
        }
        if current.search != self.delivered.search {
            changed.search.clone_from(&current.search);
        }
        if current.settings != self.delivered.settings {
            changed.settings.clone_from(&current.settings);
        }
        if current.theme != self.delivered.theme {
            changed.theme.clone_from(&current.theme);
        }
        if current.lifecycle != self.delivered.lifecycle {
            changed.lifecycle.clone_from(&current.lifecycle);
        }
        self.delivered = current;
        (!changed.is_empty()).then_some(changed)
    }

    /// Every slice, as the shell last received it (the initial state before `AppStarted`).
    #[must_use]
    pub fn snapshot(&self) -> Update {
        self.delivered.clone()
    }
}

/// Sends an event into the core thread's mailbox, from any thread (catalog watchers).
pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;

/// Catalogs of replaced sessions whose first sync may still be writing their vault's index.
///
/// Keyed by the root the vault resolved to: its canonical folder, or a provider's mount. A catalog
/// opened later on the same storage waits for them (§6: one catalog per vault), whichever grant
/// led there.
pub type Retiring = Arc<Mutex<Vec<(PathBuf, VaultCatalog)>>>;

/// What a job needs to run: owned by the lanes, never by `update`.
#[derive(Clone)]
pub struct JobContext {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub host: Option<Arc<dyn Platform>>,
    /// The open vault session, shared with the `App` (its data plane).
    pub session: SessionSlot,
    pub undo: Arc<UndoStore>,
    pub retiring: Retiring,
    /// What the open job tells the index checks (the download's progress).
    pub loading: crate::loading::Loading,
    /// Where catalog events go; `None` in the `TestShell`, which reads the tree after each write.
    pub notify: Option<Notify>,
    /// A graph's physics runs on its own thread; off in the `TestShell`, whose tests step it.
    pub graph_physics: bool,
}

impl std::fmt::Debug for JobContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobContext")
            .field("data_dir", &self.data_dir)
            .field("cache_dir", &self.cache_dir)
            .finish_non_exhaustive()
    }
}

impl JobContext {
    #[must_use]
    pub fn new(config: &AppConfig, platform: Option<Arc<dyn Platform>>) -> Self {
        let cache_dir = PathBuf::from(&config.cache_dir);
        let data_dir = PathBuf::from(&config.data_dir);
        vault::init_environment(&cache_dir);
        vault::migrate_drafts(&cache_dir, &data_dir);
        Self {
            data_dir,
            cache_dir,
            host: platform,
            session: SessionSlot::default(),
            undo: Arc::default(),
            retiring: Retiring::default(),
            loading: crate::loading::Loading::default(),
            notify: None,
            graph_physics: true,
        }
    }

    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one arm per job")]
    pub fn run(&self, job: Job) -> JobResult {
        match job {
            Job::LoadPrefs => JobResult::PrefsLoaded(prefs::load(&self.data_dir)),
            Job::SavePrefs(prefs) => JobResult::PrefsSaved(prefs::save(&self.data_dir, &prefs)),
            Job::OpenVault { session, target } => JobResult::VaultOpened {
                session,
                result: self.open(session, &target),
            },
            Job::CloseVault { session } => {
                if vault::current(&self.session, session).is_some() {
                    self.replace(None);
                }
                JobResult::VaultClosed
            }
            Job::ReadTree { session } => JobResult::TreeRead {
                session,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.entries()),
            },
            Job::RefreshTree { session } => JobResult::TreeRefreshed {
                session,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| {
                        current
                            .catalog()
                            .refresh_paths(vec![current.root().to_owned()]);
                        current.entries()
                    }),
            },
            Job::File { session, id, op } => {
                let vault::Applied { result, tree } =
                    vault::apply(&self.session, session, &op, &self.undo);
                JobResult::FileDone {
                    session,
                    id,
                    op,
                    result,
                    tree,
                }
            }
            Job::ReadNote {
                session,
                visit,
                path,
            } => JobResult::NoteRead {
                session,
                visit,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.read_note(&path)),
            },
            Job::ToggleTask {
                session,
                visit,
                path,
                mark,
                checked,
                expected,
            } => JobResult::TaskToggled {
                session,
                visit,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.toggle_task(&path, mark, checked, &expected)),
            },
            Job::ReadTodo {
                session,
                visit,
                path,
                edits,
            } => JobResult::TodoRead {
                session,
                visit,
                edits,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.read_todo(&path)),
            },
            Job::WriteTodo {
                session,
                visit,
                path,
                base,
                text,
            } => JobResult::TodoWritten {
                session,
                visit,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.write_todo(&path, &base, &text)),
            },
            Job::FollowLink {
                session,
                visit,
                from,
                url,
            } => JobResult::LinkFollowed {
                session,
                visit,
                outcome: vault::current(&self.session, session)
                    .and_then(|current| current.follow(&from, &url)),
                url,
            },
            Job::SaveNote {
                session,
                generation,
                path,
                base,
                text,
            } => JobResult::NoteSaved {
                session,
                generation,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.save_note(&path, &base, &text)),
                text,
            },
            Job::StageDraft {
                session,
                generation,
                path,
                base,
                text,
            } => JobResult::DraftStaged {
                session,
                generation,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.stage_draft(&path, &base, &text)),
            },
            Job::FindNote {
                session,
                generation,
                path,
                candidates,
                base,
                text,
            } => JobResult::NoteFound {
                session,
                generation,
                found: vault::current(&self.session, session)
                    .and_then(|current| current.find_note(&path, &candidates, &base, &text)),
                path,
            },
            Job::CheckNote {
                session,
                generation,
                path,
            } => JobResult::NoteChecked {
                session,
                generation,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.read_text(&path)),
            },
            Job::Suggest {
                session,
                generation,
                seq,
                query,
                path,
            } => JobResult::Suggested {
                session,
                generation,
                seq,
                suggestions: vault::current(&self.session, session)
                    .map_or_default(|current| current.suggest(&query, &path)),
                query,
            },
            Job::CheckIndex { session } => self.check_index(session),
            Job::Search {
                session,
                seq,
                query,
            } => JobResult::Searched {
                session,
                seq,
                hits: vault::current(&self.session, session)
                    .map_or_default(|current| current.search(&query)),
                query,
            },
            Job::QueryBase {
                session,
                visit,
                path,
                view,
                seq,
                locale,
            } => JobResult::BaseQueried {
                session,
                visit,
                seq,
                queried: vault::current(&self.session, session).map_or_else(
                    || crate::base::BaseQueried {
                        source: String::new(),
                        writable: false,
                        views: Vec::new(),
                        selected: None,
                        data: Err("the vault was closed".to_owned()),
                        draft: None,
                        draft_conflict: None,
                    },
                    |current| {
                        crate::base::query(
                            &current,
                            &path,
                            view.as_deref(),
                            &crate::base::GraphOptions {
                                locale: &locale,
                                physics: self.graph_physics,
                            },
                        )
                    },
                ),
            },
            Job::WriteBase {
                session,
                visit,
                write,
                purpose,
            } => JobResult::BaseWritten {
                session,
                visit,
                purpose,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.write_base(&write)),
            },
            Job::ForgetUndo { token } => {
                self.undo
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&token);
                JobResult::UndoForgotten
            }
        }
    }

    /// Closes the open session, releasing its grant: the app object is going away.
    pub fn close(&self) {
        self.replace(None);
    }

    /// Puts `next` in the slot. The session it replaces is dropped, which releases its grant;
    /// its catalog, if its first sync still runs, retires until a catalog on the same vault opens.
    fn replace(&self, next: Option<Arc<vault::VaultSession>>) {
        let old = std::mem::replace(
            &mut *self.session.lock().unwrap_or_else(PoisonError::into_inner),
            next,
        );
        if let Some(old) = old.as_ref() {
            self.retire(old.root(), old.catalog());
        }
        drop(old);
    }

    /// Keeps `catalog`, of the vault stored at `root`, while its first sync runs: a later catalog
    /// of the same storage waits for it ([`Self::settle`]).
    fn retire(&self, root: &Path, catalog: &VaultCatalog) {
        let mut retiring = self.retiring.lock().unwrap_or_else(PoisonError::into_inner);
        retiring.retain(|(_, catalog)| catalog.state() == CatalogState::Syncing);
        if catalog.state() == CatalogState::Syncing {
            retiring.push((root.to_owned(), catalog.clone()));
        }
    }

    /// Waits for every retiring catalog of the storage at `root`: A → B → A must not overlap two
    /// first syncs of A, nor a switch away from the documentation and back (its cache outlives
    /// sessions). Keyed by where the vault resolved, not by its grant: two grants of one folder
    /// share its index.
    fn settle(&self, root: &Path) {
        let mut waiting: Vec<VaultCatalog> = Vec::new();
        self.retiring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(vault, catalog)| {
                let same = vault == root;
                if same {
                    waiting.push(catalog.clone());
                }
                !same
            });
        for catalog in waiting {
            let _ = catalog.await_initial_sync();
        }
    }

    /// Where opening `session` stands: downloading while its open job runs, then indexing until
    /// its catalog's first sync ends (`state`, logged once with its duration).
    fn check_index(&self, session: u64) -> JobResult {
        let Some(current) = vault::current(&self.session, session) else {
            // Still opening (a closed or failed session's result is dropped by `update`).
            return JobResult::Indexed {
                session,
                state: None,
                progress: loading::download_progress(&self.loading, session),
            };
        };
        let catalog = current.catalog();
        let state = match catalog.state() {
            CatalogState::Syncing => None,
            CatalogState::Ready => Some(true),
            CatalogState::Failed => Some(false),
        };
        let synced = catalog.progress();
        if state.is_some()
            && let (Some(host), Some(took)) = (
                self.host.as_ref(),
                loading::indexed_after(&self.loading, session),
            )
        {
            host.log(format!(
                "indexing: {} of {} files {} in {} ms",
                synced.done,
                synced.total,
                if state == Some(true) {
                    "indexed"
                } else {
                    "failed"
                },
                took.as_millis()
            ));
        }
        JobResult::Indexed {
            session,
            state,
            progress: state.is_none().then(|| loading::LoadProgress {
                step: loading::VaultLoadStep::Indexing,
                done: u32::try_from(synced.done).unwrap_or(u32::MAX),
                total: u32::try_from(synced.total).unwrap_or(u32::MAX),
            }),
        }
    }

    fn open(&self, session: u64, target: &VaultRef) -> Result<Opened, String> {
        // The old session goes first: one catalog per vault, and its grant is released.
        self.replace(None);
        let opened = vault::open(
            session,
            target,
            self.host.as_ref(),
            &self.cache_dir,
            &self.data_dir,
            &|root| self.settle(root),
            &mut |done, total| loading::downloading(&self.loading, session, done, total),
        )?;
        loading::indexing(&self.loading, session);
        let listing = std::time::Instant::now();
        // Subscribed before the first listing: a change while it runs is reported, and `update`
        // reads the tree again once the vault is open.
        self.subscribe(session, &opened);
        let entries = match opened.entries() {
            Ok(entries) => {
                if let Some(host) = &self.host {
                    host.log(format!(
                        "tree: {} entries listed in {} ms",
                        entries.len(),
                        listing.elapsed().as_millis()
                    ));
                }
                entries
            }
            Err(error) => {
                // The catalog started: it retires like a replaced session's.
                self.retire(opened.root(), opened.catalog());
                return Err(error);
            }
        };
        let name = target
            .grant()
            .map(|_| datalith_vault::path::display_name(opened.root()).to_owned());
        let writable = opened.writable();
        let root = opened.root().to_string_lossy().into_owned();
        self.replace(Some(Arc::new(opened)));
        Ok(Opened {
            name,
            writable,
            entries,
            root,
        })
    }

    /// Forwards the catalog's changes as `VaultChanged`, when the runtime listens.
    fn subscribe(&self, session: u64, opened: &vault::VaultSession) {
        let Some(notify) = &self.notify else {
            return;
        };
        // Both end when the catalog, and with it the senders, is dropped.
        let events = opened.catalog().events();
        let tree = opened.catalog().tree_events();
        let indexed = Arc::clone(notify);
        let root = opened.root().to_owned();
        let _ = std::thread::Builder::new()
            .name("datalith-vault-events".into())
            .spawn(move || {
                for event in events {
                    if event.structure_changed {
                        indexed(Event::VaultChanged { session });
                    }
                    // Files whose content changed (on disk, by a sync, by another app).
                    let paths: Vec<String> = event
                        .paths
                        .iter()
                        .map(|path| vault::relative(&root, path))
                        .collect();
                    if !paths.is_empty() {
                        indexed(Event::FilesChanged { session, paths });
                    }
                }
            });
        // Empty folders and plain files: entries of the tree the index never reports.
        let notify = Arc::clone(notify);
        let _ = std::thread::Builder::new()
            .name("datalith-vault-tree".into())
            .spawn(move || {
                for () in tree {
                    notify(Event::VaultChanged { session });
                }
            });
    }
}
