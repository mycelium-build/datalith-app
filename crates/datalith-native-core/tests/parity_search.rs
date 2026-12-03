//! Search parity with the desktop palette (architecture §7.4), through the core's search slice:
//! the query typed in the panel, its debounce, the `SearchView` a shell draws.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use std::path::Path;

use datalith_native_core::search::DEBOUNCE;
use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, LayoutClass, PlatformKind, ScoreTier, SearchBody, SearchHit, SearchView,
};
use serde_json::{Value, json};
use support::{TIGHT, assert_matches, golden};

const SEARCH_RANKING: &str = include_str!("../../../fixtures/parity/golden/search_ranking.json");
const SEARCH_PRESENTATION: &str =
    include_str!("../../../fixtures/parity/golden/search_presentation.json");

/// The core with `copy`'s vault open and search open, in `dir`.
fn searching(dir: &Path, copy: fn(&Path) -> std::io::Result<()>) -> TestShell {
    let vault = dir.join("vault");
    copy(&vault).unwrap_or_else(|error| panic!("copy the fixture vault: {error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    });
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    shell.await_index();
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(shell.state().search_open, "search did not open");
    shell
}

/// What the panel shows once `query` is typed and its debounce ran out.
fn search(shell: &mut TestShell, query: &str) -> SearchView {
    shell.dispatch(Action::SearchQueryChanged {
        query: query.to_owned(),
    });
    shell.advance(DEBOUNCE);
    shell
        .snapshot()
        .search
        .unwrap_or_else(|| panic!("no search slice"))
}

fn hits(view: &SearchView) -> Vec<SearchHit> {
    match &view.body {
        SearchBody::Results { hits } => hits.clone(),
        _ => Vec::new(),
    }
}

/// Byte offsets of `text` for UTF-16 offsets: the core reports highlights in UTF-16 units, the
/// golden in UTF-8 bytes, as the desktop has them.
fn utf8_offset(text: &str, utf16: u32) -> usize {
    let target = usize::try_from(utf16).unwrap_or_default();
    let mut units = 0_usize;
    for (byte, character) in text.char_indices() {
        if units >= target {
            return byte;
        }
        units = units.saturating_add(character.len_utf16());
    }
    text.len()
}

/// Lists each run of consecutive hits with equal score labels by path, in both lists: the
/// ranking is compared, only the order of ties is not a rule.
fn sort_ties<T>(hits: &mut [T], label: impl Fn(&T) -> String, path: impl Fn(&T) -> String) {
    let mut start = 0;
    while start < hits.len() {
        let first = label(&hits[start]);
        let run = hits[start..]
            .iter()
            .take_while(|hit| label(hit) == first)
            .count();
        let end = start.saturating_add(run);
        hits[start..end].sort_by_key(&path);
        start = end;
    }
}

/// The golden's hits as the panel labels them.
fn golden_hits(expected: &Value) -> Value {
    let mut hits: Vec<Value> = expected.as_array().map_or_default(|hits| {
        hits.iter()
            .map(|hit| {
                json!({
                    "path": hit["path"],
                    "name": hit["name"],
                    "score": format!("{:.2}", hit["score"].as_f64().unwrap_or_default()),
                    "excerpt": hit["excerpt"],
                    "highlights": hit["highlights"],
                })
            })
            .collect()
    });
    sort_ties(
        &mut hits,
        |hit| hit["score"].as_str().unwrap_or_default().to_owned(),
        |hit| hit["path"].as_str().unwrap_or_default().to_owned(),
    );
    Value::Array(hits)
}

fn core_hits(view: &SearchView) -> Value {
    let mut hits = hits(view);
    sort_ties(&mut hits, |hit| hit.score.clone(), |hit| hit.path.clone());
    Value::Array(
        hits.iter()
            .map(|hit| {
                json!({
                    "path": hit.path,
                    "name": hit.name,
                    "score": hit.score,
                    "excerpt": hit.excerpt,
                    "highlights": hit
                        .highlights
                        .iter()
                        .map(|range| json!([
                            utf8_offset(&hit.excerpt, range.start),
                            utf8_offset(&hit.excerpt, range.end),
                        ]))
                        .collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

#[test]
fn search_ranking_matches_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = searching(dir.path(), datalith_vault::testing::copy_parity_vault);
    let expected = golden(SEARCH_RANKING);
    let queries = expected.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!queries.is_empty(), "the golden lists no query");
    for entry in queries {
        let query = entry["query"].as_str().unwrap_or_default();
        let view = search(&mut shell, query);
        assert_matches(
            &format!("search {query:?}"),
            &golden_hits(&entry["hits"]),
            &core_hits(&view),
            TIGHT,
        );
    }
}

/// The hint, or per hit the badge and its tier, as the desktop palette shows them.
#[test]
fn search_presentation_matches_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = searching(dir.path(), datalith_vault::testing::copy_parity_vault);
    let expected = golden(SEARCH_PRESENTATION);
    let queries = expected.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!queries.is_empty(), "the golden lists no query");
    // An empty query lists the recent files: none were shown yet, so the hint shows.
    shell.dispatch(Action::SearchSettled { open: false });
    shell.dispatch(Action::SearchSettled { open: true });
    for entry in queries {
        let query = entry["query"].as_str().unwrap_or_default();
        let view = search(&mut shell, query);
        let hint = match &view.body {
            SearchBody::Hint { text } => json!(text),
            SearchBody::Results { .. } => Value::Null,
            other => panic!("search {query:?}: {other:?}"),
        };
        let mut shown = hits(&view);
        sort_ties(&mut shown, |hit| hit.score.clone(), |hit| hit.path.clone());
        let mut golden_hits: Vec<Value> = entry["hits"].as_array().cloned().unwrap_or_default();
        sort_ties(
            &mut golden_hits,
            |hit| hit["label"].as_str().unwrap_or_default().to_owned(),
            |hit| hit["path"].as_str().unwrap_or_default().to_owned(),
        );
        let actual = json!({
            "query": query,
            "hint": hint,
            "hits": shown
                .iter()
                .map(|hit| json!({
                    "path": hit.path,
                    "label": hit.score,
                    "tier": match hit.tier {
                        ScoreTier::High => "high",
                        ScoreTier::Medium => "medium",
                        ScoreTier::Low => "low",
                    },
                }))
                .collect::<Vec<_>>(),
        });
        let expected = json!({ "query": query, "hint": entry["hint"], "hits": golden_hits });
        assert_matches(&format!("search {query:?}"), &expected, &actual, TIGHT);
    }
}

/// Scores read off the desktop capture `desktop-captures/03-search/search-results-light.png`
/// (handbook repository): the query `search` in a copy of `docs/vault`, Datalith 1.1.2.
#[test]
fn captured_search_scores() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = searching(dir.path(), datalith_vault::testing::copy_docs_vault);
    let view = search(&mut shell, "search");
    let shown: Vec<(String, String)> = hits(&view)
        .iter()
        .take(7)
        .map(|hit| (hit.name.clone(), hit.score.clone()))
        .collect();
    let captured = [
        ("Search.md", "26.10"),
        ("FileTypes.md", "7.27"),
        ("TodoTxt.md", "3.17"),
        ("Tour.todotxt", "3.03"),
        ("Welcome.md", "2.68"),
        ("Basics.md", "2.63"),
        ("Shortcuts.md", "2.50"),
    ]
    .map(|(name, score)| (name.to_owned(), score.to_owned()));
    assert_eq!(shown, captured);
}
