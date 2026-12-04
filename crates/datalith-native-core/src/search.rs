//! The search slice (S4C): the query, its debounce, results for the latest query only, the hints,
//! the recent files and the index's state (architecture §2.3, §11).
//!
//! The ranking is the desktop's (`VaultCatalog::search`); hints, the 3-byte minimum, the score
//! label and its tier are `datalith_vault::search::presentation`, which the desktop palette uses.

use std::time::Duration;

use datalith_vault::search::presentation::{self, Hint, ScoreTier as Tier};

use crate::IconId;
use crate::catalog::{CommandId, ScreenId, SurfaceId, SurfaceView, surface_view};
use crate::editor::TextRange;
use crate::files::{self, OpenVault};
use crate::strings::{self, TextId};
use crate::update::{Job, Outbox, State, TimerId, TimerOp};

/// How long the query waits after the last keystroke before it is searched.
pub const DEBOUNCE: Duration = Duration::from_millis(120);
/// How often a vault's index is checked while it is built.
pub const INDEX_POLL: Duration = Duration::from_millis(250);
/// The recent files a vault keeps for the empty search (§11).
pub const MAX_RECENT_FILES: usize = 20;

/// What `update` knows of the search panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    /// As typed in the shell's field.
    pub query: String,
    /// Raised by each query and each refresh: a result of an older one is dropped.
    pub seq: u64,
    /// The last results that came back, and the trimmed query they are for.
    pub results: Option<(String, Vec<Found>)>,
}

/// A hit as the search job returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Vault-relative.
    pub path: String,
    pub name: String,
    pub score: String,
    pub tier: ScoreTier,
    pub excerpt: String,
    /// UTF-16 ranges of `excerpt`.
    pub highlights: Vec<TextRange>,
}

/// Where building the open vault's index stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Index {
    #[default]
    Building,
    Ready,
    Failed,
}

/// A score's tint: success, warning or info (the desktop's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ScoreTier {
    High,
    Medium,
    Low,
}

impl From<Tier> for ScoreTier {
    fn from(tier: Tier) -> Self {
        match tier {
            Tier::High => Self::High,
            Tier::Medium => Self::Medium,
            Tier::Low => Self::Low,
        }
    }
}

/// A result row.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SearchHit {
    /// Vault-relative: the row id, sent back in `SearchHitOpened`.
    pub path: String,
    /// In full, extension included, as on the desktop.
    pub name: String,
    /// `folder/`, or `/` at the root, when another file of the vault has the same name.
    pub folder: Option<String>,
    pub icon: IconId,
    /// The score's badge, two decimals.
    pub score: String,
    pub tier: ScoreTier,
    pub excerpt: String,
    /// UTF-16 ranges of `excerpt` that matched.
    pub highlights: Vec<TextRange>,
}

/// A recent file of the empty search.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct RecentRow {
    /// Vault-relative: the row id, sent back in `RecentOpened`.
    pub path: String,
    pub name: String,
    /// As [`SearchHit::folder`].
    pub folder: Option<String>,
    pub icon: IconId,
}

listed_enum! {
/// What the search panel's body shows (a closed kind).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SearchBody {
    /// No result to list: why, or what to do.
    Hint { text: String },
    /// The vault's index is being built: nothing can be searched yet.
    Indexing { text: String },
    /// The query waits for its results.
    Searching { text: String },
    /// The query is empty: the files shown last, most recent first.
    Recents { title: String, rows: Vec<RecentRow> },
    Results { hits: Vec<SearchHit> },
}
}

/// The search panel (§2.3). The typed text stays in the shell's field.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SearchView {
    /// The query the core holds, for a field created again.
    pub query: String,
    /// The field's placeholder.
    pub placeholder: String,
    /// What a screen reader calls the field.
    pub label: String,
    /// Beside the field: Cancel.
    pub bar: SurfaceView,
    pub body: SearchBody,
}

/// The panel, from the state.
#[must_use]
pub fn view(state: &State) -> SearchView {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let context = files::context(state, ScreenId::Search);
    SearchView {
        query: state.search.query.clone(),
        placeholder: text(TextId::SearchPlaceholder),
        label: text(TextId::SearchLabel),
        bar: surface_view(SurfaceId::SearchBar, &context, locale),
        body: body(state),
    }
}

fn body(state: &State) -> SearchBody {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let hint = |hint: Hint| SearchBody::Hint {
        text: text(match hint {
            Hint::Empty => TextId::SearchHintEmpty,
            Hint::TooShort => TextId::SearchHintTooShort,
            Hint::NoMatch => TextId::SearchHintNoMatch,
        }),
    };
    let Some(vault) = files::ready(state) else {
        return hint(Hint::Empty);
    };
    match vault.index {
        Index::Building => {
            return SearchBody::Indexing {
                text: text(TextId::SearchIndexing),
            };
        }
        Index::Failed => {
            return SearchBody::Hint {
                text: text(TextId::SearchIndexFailed),
            };
        }
        Index::Ready => {}
    }
    let search = &state.search;
    let Some(query) = presentation::searchable(&search.query) else {
        let rows = recent_rows(vault);
        if search.query.trim().is_empty() && !rows.is_empty() {
            return SearchBody::Recents {
                title: text(TextId::SearchRecent),
                rows,
            };
        }
        return hint(presentation::hint(&search.query, false).unwrap_or(Hint::Empty));
    };
    match &search.results {
        Some((done, hits)) if done == query => {
            if hits.is_empty() {
                hint(Hint::NoMatch)
            } else {
                SearchBody::Results {
                    hits: hits
                        .iter()
                        .map(|found| SearchHit {
                            path: found.path.clone(),
                            name: found.name.clone(),
                            folder: folder(vault, &found.path),
                            icon: icon(vault, &found.path),
                            score: found.score.clone(),
                            tier: found.tier,
                            excerpt: found.excerpt.clone(),
                            highlights: found.highlights.clone(),
                        })
                        .collect(),
                }
            }
        }
        _ => SearchBody::Searching {
            text: text(TextId::SearchSearching),
        },
    }
}

fn recent_rows(vault: &OpenVault) -> Vec<RecentRow> {
    vault
        .recent_files
        .iter()
        .filter(|path| vault.entry(path).is_some())
        .map(|path| RecentRow {
            path: path.clone(),
            name: file_name(path).to_owned(),
            folder: folder(vault, path),
            icon: icon(vault, path),
        })
        .collect()
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The folder of `path`, when another file of the vault has the same name (case aside).
fn folder(vault: &OpenVault, path: &str) -> Option<String> {
    let name = file_name(path).to_lowercase();
    let ambiguous = vault
        .entries
        .iter()
        .filter(|entry| !entry.is_folder() && entry.name.to_lowercase() == name)
        .nth(1)
        .is_some();
    ambiguous.then(|| {
        let parent = files::parent(path);
        if parent.is_empty() {
            "/".to_owned()
        } else {
            format!("{parent}/")
        }
    })
}

fn icon(vault: &OpenVault, path: &str) -> IconId {
    vault
        .entry(path)
        .map_or(IconId::File, |entry| files::row_icon(entry.kind, false))
}

/// The query typed in the field.
pub fn query_changed(state: &mut State, query: &str, out: &mut Outbox) {
    if !state.search_open || state.search.query == query {
        return;
    }
    query.clone_into(&mut state.search.query);
    schedule(state, out);
}

/// Searches the query again after the debounce, if it can be searched; a result already on its
/// way is dropped.
fn schedule(state: &mut State, out: &mut Outbox) {
    state.search.seq = state.search.seq.saturating_add(1);
    let ready = files::ready(state).is_some_and(|vault| vault.index == Index::Ready);
    if ready && presentation::searchable(&state.search.query).is_some() {
        out.timers.push(TimerOp::Arm {
            id: TimerId::Search,
            after: DEBOUNCE,
        });
    } else {
        out.timers.push(TimerOp::Cancel {
            id: TimerId::Search,
        });
    }
}

/// The debounce ran out: the query is searched.
pub fn due(state: &mut State, out: &mut Outbox) {
    let Some(vault) = files::ready(state) else {
        return;
    };
    if !state.search_open || vault.index != Index::Ready {
        return;
    }
    let Some(query) = presentation::searchable(&state.search.query) else {
        return;
    };
    out.jobs.push(Job::Search {
        session: vault.session,
        seq: state.search.seq,
        query: query.to_owned(),
    });
}

/// A search came back: kept only when it is for the latest query.
pub fn searched(state: &mut State, seq: u64, query: String, hits: Vec<Found>) {
    if seq == state.search.seq && state.search_open {
        state.search.results = Some((query, hits));
    }
}

/// Where the vault's index stands: still built, it is checked again later; built or failed, a
/// query typed meanwhile is searched now.
pub fn indexed(
    state: &mut State,
    session: u64,
    index: Option<bool>,
    progress: Option<crate::loading::LoadProgress>,
    out: &mut Outbox,
) {
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
    else {
        return;
    };
    vault.loading = progress;
    let Some(ok) = index else {
        out.timers.push(TimerOp::Arm {
            id: TimerId::Index,
            after: INDEX_POLL,
        });
        return;
    };
    vault.index = if ok { Index::Ready } else { Index::Failed };
    if state.search_open {
        schedule(state, out);
    }
}

/// Checks the open vault's index again, while it is built (or the vault still opens).
pub fn check_index(state: &mut State, out: &mut Outbox) {
    if let Some(vault) = state
        .vault
        .as_ref()
        .filter(|vault| vault.index == Index::Building)
    {
        out.jobs.push(Job::CheckIndex {
            session: vault.session,
        });
    }
}

/// The vault's files changed: the results shown are searched again.
pub fn refresh(state: &mut State, out: &mut Outbox) {
    if state.search_open && presentation::searchable(&state.search.query).is_some() {
        schedule(state, out);
    }
}

/// Search opens or closes: the panel starts empty either way.
pub fn reset(state: &mut State, out: &mut Outbox) {
    state.search.query.clear();
    state.search.results = None;
    state.search.seq = state.search.seq.saturating_add(1);
    out.timers.push(TimerOp::Cancel {
        id: TimerId::Search,
    });
}

/// Closes search, if it is open. Returns whether it was.
pub fn close(state: &mut State, out: &mut Outbox) -> bool {
    if !state.search_open {
        return false;
    }
    state.search_open = false;
    reset(state, out);
    true
}

/// A result or a recent file: search closes and the file opens in a new trail (§11, decision 1).
pub fn open(state: &mut State, path: &str, out: &mut Outbox) {
    if !close(state, out) {
        return;
    }
    files::file_opened(state, path, out);
}

/// The panel's commands: Cancel.
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) -> bool {
    if id != CommandId::SearchClose {
        return false;
    }
    close(state, out);
    true
}

/// `path` was shown: it leads the recent files.
pub fn shown(vault: &mut OpenVault, path: &str) {
    vault.recent_files.retain(|recent| recent != path);
    vault.recent_files.insert(0, path.to_owned());
    vault.recent_files.truncate(MAX_RECENT_FILES);
}
