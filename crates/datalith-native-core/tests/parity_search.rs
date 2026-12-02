//! Search parity with the desktop palette (architecture §7.4).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use datalith_android_ffi::Hit;
use serde_json::{Value, json};
use support::{AndroidVault, TIGHT, assert_matches, golden, number};

const SEARCH_RANKING: &str = include_str!("../../../fixtures/parity/golden/search_ranking.json");

/// Byte offsets of `text` for UTF-16 offsets: the app reports highlights in UTF-16 units, the
/// golden in UTF-8 bytes, as the desktop has them.
fn utf8_offset(text: &str, utf16: i32) -> usize {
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

/// Lists each run of consecutive hits with equal scores by path, as the golden does
/// (`datalith_parity::desktop::sort_ties_by_path`), and keeps the order the app returned
/// otherwise: the ranking is compared, only the order of ties is not a rule.
fn sort_ties_by_path(hits: &mut [Hit]) {
    let mut start = 0;
    while start < hits.len() {
        let score = hits[start].score;
        let run = hits[start..]
            .iter()
            .take_while(|hit| hit.score.to_bits() == score.to_bits())
            .count();
        let end = start.saturating_add(run);
        hits[start..end].sort_by(|a, b| a.path.cmp(&b.path));
        start = end;
    }
}

fn android_hits(vault: &AndroidVault, query: &str) -> Value {
    let mut hits = vault
        .vault
        .search(query)
        .unwrap_or_else(|error| panic!("search {query}: {error}"));
    sort_ties_by_path(&mut hits);
    Value::Array(
        hits.iter()
            .map(|hit| {
                json!({
                    "path": hit.path,
                    "name": hit.name,
                    "score": number(hit.score),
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
    let vault = AndroidVault::parity("search-ranking");
    let expected = golden(SEARCH_RANKING);
    let queries = expected.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!queries.is_empty(), "the golden lists no query");
    for entry in queries {
        let query = entry["query"].as_str().unwrap_or_default();
        assert_matches(
            &format!("search {query:?}"),
            &entry["hits"],
            &android_hits(&vault, query),
            TIGHT,
        );
    }
}

/// Scores read off the desktop capture `desktop-captures/03-search/search-results-light.png`
/// (handbook repository): the query `search` in a copy of `docs/vault`, Datalith 1.1.2.
#[test]
fn captured_search_scores() {
    let vault = AndroidVault::docs("captured-search");
    let hits = vault
        .vault
        .search("search")
        .unwrap_or_else(|error| panic!("search: {error}"));
    let shown: Vec<(String, String)> = hits
        .iter()
        .take(7)
        .map(|hit| (hit.name.clone(), format!("{:.2}", hit.score)))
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
