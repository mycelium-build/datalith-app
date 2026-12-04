//! `search_state_rules` (architecture §7.4, spec §5.3): the empty query lists the recent files,
//! a query is searched once its debounce runs out, a result of an older query is dropped, and
//! nothing is searched while the vault's index is built. Opening a result closes search and
//! starts a new trail (§11, decision 1).
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};
use std::time::Duration;

use datalith_native_core::search::{DEBOUNCE, MAX_RECENT_FILES};
use datalith_native_core::testing::TestShell;
use datalith_native_core::update::{Event, Job, JobResult, TimerId};
use datalith_native_core::{
    Action, AppConfig, CommandId, FileRowKind, LayoutClass, LinkVault, PlatformKind, SearchBody,
    SearchView,
};

type TestResult = Result<(), String>;

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

fn vault(dir: &Path) -> Result<PathBuf, String> {
    let vault = dir.join("vault");
    datalith_vault::testing::copy_docs_vault(&vault).map_err(error)?;
    vault.canonicalize().map_err(error)
}

fn opened(dir: &Path, shell: TestShell) -> Result<TestShell, String> {
    let mut shell = shell;
    let vault = vault(dir)?;
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    shell.complete_jobs();
    shell.await_index();
    Ok(shell)
}

fn view(shell: &TestShell) -> Result<SearchView, String> {
    shell
        .snapshot()
        .search
        .ok_or_else(|| "no search slice".to_owned())
}

fn body(shell: &TestShell) -> Result<SearchBody, String> {
    view(shell).map(|view| view.body)
}

fn hint(shell: &TestShell) -> Result<String, String> {
    match body(shell)? {
        SearchBody::Hint { text } => Ok(text),
        other => Err(format!("not a hint: {other:?}")),
    }
}

fn hit_paths(shell: &TestShell) -> Result<Vec<String>, String> {
    match body(shell)? {
        SearchBody::Results { hits } => Ok(hits.into_iter().map(|hit| hit.path).collect()),
        other => Err(format!("no results: {other:?}")),
    }
}

fn recent_paths(shell: &TestShell) -> Result<Vec<String>, String> {
    match body(shell)? {
        SearchBody::Recents { title, rows } => {
            assert_eq!(title, "Recent");
            Ok(rows.into_iter().map(|row| row.path).collect())
        }
        other => Err(format!("no recent files: {other:?}")),
    }
}

fn open_search(shell: &mut TestShell) {
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(shell.state().search_open, "search did not open");
}

fn type_query(shell: &mut TestShell, query: &str) {
    shell.dispatch(Action::SearchQueryChanged {
        query: query.to_owned(),
    });
}

fn open(shell: &mut TestShell, path: &str) {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
}

fn searches(shell: &TestShell) -> usize {
    shell
        .jobs
        .iter()
        .filter(|job| matches!(job, Job::Search { .. }))
        .count()
}

/// The hints, the field's words and Cancel; each other rule has its test below.
#[test]
fn search_state_rules() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(dir.path(), TestShell::new(config(dir.path())))?;
    open_search(&mut shell);
    assert_eq!(hint(&shell)?, "Start typing to search your vault");
    type_query(&mut shell, "se");
    assert_eq!(hint(&shell)?, "Keep typing to search");
    type_query(&mut shell, "zzqqxv");
    assert!(matches!(body(&shell)?, SearchBody::Searching { .. }));
    shell.advance(DEBOUNCE);
    assert_eq!(hint(&shell)?, "No files match your query");
    let view = view(&shell)?;
    assert_eq!(view.placeholder, "Search");
    assert_eq!(view.label, "Search vault");
    assert_eq!(view.query, "zzqqxv");
    let keys: Vec<&str> = view
        .bar
        .items
        .iter()
        .map(|item| item.key.as_str())
        .collect();
    assert_eq!(keys, ["search.close"]);
    Ok(())
}

#[test]
fn a_query_waits_for_its_debounce() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(dir.path(), TestShell::new(config(dir.path())))?;
    open_search(&mut shell);
    let before = searches(&shell);
    type_query(&mut shell, "sea");
    shell.advance(DEBOUNCE.saturating_sub(Duration::from_millis(20)));
    // Each keystroke starts the wait again.
    type_query(&mut shell, "sear");
    shell.advance(DEBOUNCE.saturating_sub(Duration::from_millis(20)));
    assert_eq!(
        searches(&shell),
        before,
        "searched before the debounce ran out"
    );
    type_query(&mut shell, "search");
    shell.advance(DEBOUNCE);
    assert_eq!(searches(&shell), before.saturating_add(1));
    let paths = hit_paths(&shell)?;
    assert_eq!(paths.first().map(String::as_str), Some("Search.md"));
    Ok(())
}

#[test]
fn a_result_of_an_older_query_is_dropped() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(
        dir.path(),
        TestShell::new(config(dir.path())).deferring_jobs(),
    )?;
    open_search(&mut shell);
    type_query(&mut shell, "search");
    shell.advance(DEBOUNCE);
    let first = shell.take_job().ok_or("no search job")?;
    let Job::Search {
        session,
        seq,
        query,
    } = first
    else {
        return Err(format!("not a search: {first:?}"));
    };
    type_query(&mut shell, "basics");
    // The older search comes back after the newer query was typed: nothing shows it.
    shell.send(Event::Job(JobResult::Searched {
        session,
        seq,
        query,
        hits: Vec::new(),
    }));
    assert!(matches!(body(&shell)?, SearchBody::Searching { .. }));
    shell.advance(DEBOUNCE);
    shell.complete_jobs();
    let paths = hit_paths(&shell)?;
    assert_eq!(paths.first().map(String::as_str), Some("Basics.md"));
    // Closing search drops a search still on its way, and the next opening starts empty.
    type_query(&mut shell, "welcome");
    shell.advance(DEBOUNCE);
    shell.dispatch(Action::Command {
        id: CommandId::SearchClose,
    });
    shell.complete_jobs();
    assert!(!shell.state().search_open);
    open_search(&mut shell);
    assert_eq!(view(&shell)?.query, "");
    Ok(())
}

#[test]
fn nothing_is_searched_while_the_index_builds() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let shell = TestShell::new(config(dir.path())).deferring_jobs();
    let vault = vault(dir.path())?;
    let mut shell = shell;
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    // Everything but the check of the index: it is still being built.
    let mut session = None;
    while let Some(job) = shell.take_job() {
        if let Job::CheckIndex { session: open } = job {
            session = Some(open);
        } else {
            let result = shell.context().run(job);
            shell.send(Event::Job(result));
        }
    }
    let session = session.ok_or("no check of the index")?;
    shell.send(Event::Job(JobResult::Indexed {
        session,
        state: None,
        progress: None,
    }));
    assert!(
        shell.timers().contains_key(&TimerId::Index),
        "not checked again"
    );
    open_search(&mut shell);
    assert!(matches!(body(&shell)?, SearchBody::Indexing { .. }));
    type_query(&mut shell, "search");
    shell.advance(DEBOUNCE);
    assert!(!shell.timers().contains_key(&TimerId::Search));
    assert!(matches!(body(&shell)?, SearchBody::Indexing { .. }));
    assert_eq!(searches(&shell), 0);
    // Once built, the query typed meanwhile is searched.
    shell.await_index();
    shell.advance(DEBOUNCE);
    shell.complete_jobs();
    let paths = hit_paths(&shell)?;
    assert_eq!(paths.first().map(String::as_str), Some("Search.md"));
    // An index that failed says so.
    shell.send(Event::Job(JobResult::Indexed {
        session,
        state: Some(false),
        progress: None,
    }));
    assert_eq!(hint(&shell)?, "Couldn’t index your vault");
    Ok(())
}

#[test]
fn recent_files_lead_the_empty_search() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(dir.path(), TestShell::new(config(dir.path())))?;
    open(&mut shell, "Basics.md");
    open(&mut shell, "Welcome.md");
    open(&mut shell, "Basics.md");
    open_search(&mut shell);
    assert_eq!(recent_paths(&shell)?, ["Basics.md", "Welcome.md"]);
    // Blank is empty; a query hides them.
    type_query(&mut shell, "  ");
    assert_eq!(recent_paths(&shell)?, ["Basics.md", "Welcome.md"]);
    type_query(&mut shell, "w");
    assert_eq!(hint(&shell)?, "Keep typing to search");
    // A recent file opens in a new trail and closes search (§11, decision 1).
    shell.dispatch(Action::RecentOpened {
        path: "Welcome.md".to_owned(),
    });
    assert!(!shell.state().search_open);
    let vault = shell.state().vault.as_ref().ok_or("no vault")?;
    assert_eq!(vault.current.as_deref(), Some("Welcome.md"));
    assert!(vault.history.back.is_empty() && vault.history.forward.is_empty());
    Ok(())
}

#[test]
fn recent_files_are_bounded_follow_renames_and_deletes_and_persist() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(dir.path(), TestShell::new(config(dir.path())))?;
    let files: Vec<String> = shell
        .state()
        .vault
        .as_ref()
        .ok_or("no vault")?
        .entries
        .iter()
        .filter(|entry| entry.kind == FileRowKind::Note)
        .map(|entry| entry.path.clone())
        .collect();
    assert!(
        files.len() > MAX_RECENT_FILES,
        "too few notes in the sample vault"
    );
    for path in &files {
        open(&mut shell, path);
    }
    open(&mut shell, "Basics.md");
    let recents = shell
        .state()
        .vault
        .as_ref()
        .ok_or("no vault")?
        .recent_files
        .clone();
    assert_eq!(recents.len(), MAX_RECENT_FILES);
    assert_eq!(recents.first().map(String::as_str), Some("Basics.md"));
    // Renamed, then deleted.
    shell.dispatch(Action::RowLongPressed {
        path: "Basics.md".to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileRename,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Renamed.md".to_owned(),
    });
    let recents = &shell.state().vault.as_ref().ok_or("no vault")?.recent_files;
    assert_eq!(recents.first().map(String::as_str), Some("Renamed.md"));
    assert!(!recents.iter().any(|path| path == "Basics.md"));
    let second = recents.get(1).cloned().ok_or("one recent file")?;
    shell.dispatch(Action::RowLongPressed {
        path: second.clone(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileDelete,
    });
    let recents = &shell.state().vault.as_ref().ok_or("no vault")?.recent_files;
    assert!(!recents.contains(&second), "a deleted file stays recent");
    // They come back with the vault after a relaunch.
    let kept = recents.clone();
    shell.dispatch(Action::AppPaused);
    shell.complete_jobs();
    drop(shell);
    let mut again = TestShell::new(config(dir.path()));
    again.dispatch(Action::AppStarted);
    again.complete_jobs();
    let reopened = &again.state().vault.as_ref().ok_or("no vault")?.recent_files;
    assert_eq!(reopened.get(1..), kept.get(1..));
    Ok(())
}

#[test]
fn search_never_opens_by_itself_and_closes_with_the_vault() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = opened(dir.path(), TestShell::new(config(dir.path())))?;
    // Not from the drawer.
    shell.dispatch(Action::DrawerSettled { open: true });
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(!shell.state().search_open);
    shell.dispatch(Action::DrawerSettled { open: false });
    // A query typed while closed is ignored.
    type_query(&mut shell, "search");
    assert_eq!(view(&shell)?.query, "");
    open_search(&mut shell);
    type_query(&mut shell, "search");
    shell.advance(DEBOUNCE);
    // Escape closes it.
    shell.dispatch(Action::Dismiss);
    assert!(!shell.state().search_open);
    assert_eq!(view(&shell)?.query, "");
    // A link that opens another vault closes it.
    open_search(&mut shell);
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Documentation,
        path: "Welcome.md".to_owned(),
    });
    assert!(!shell.state().search_open);
    Ok(())
}
