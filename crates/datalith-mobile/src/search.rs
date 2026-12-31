//! Ranked desktop results. Both native text APIs address UTF-16 code units.
use crate::{Entry, IndexState, MobileCatalog, VaultError, files::entry};

#[derive(Debug, PartialEq, Eq, uniffi::Record)]
pub struct MatchRange {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, uniffi::Record)]
pub struct RankedHit {
    pub item: Entry,
    pub score: f32,
    pub snippet: String,
    pub highlights: Vec<MatchRange>,
    /// Relative to the best result for this query, rounded to 1 through 100.
    #[uniffi(default = 100)]
    pub display_score: u32,
}

#[derive(uniffi::Record)]
pub struct SearchLimits {
    pub choices: Vec<i32>,
    pub default_limit: i32,
}

const LIMITS: [usize; 4] = [10, DEFAULT_SEARCH_LIMIT, 50, 100];

#[uniffi::export]
#[must_use]
pub fn search_limits() -> SearchLimits {
    SearchLimits {
        choices: LIMITS
            .into_iter()
            .filter_map(|n| i32::try_from(n).ok())
            .collect(),
        default_limit: i32::try_from(DEFAULT_SEARCH_LIMIT).unwrap_or_default(),
    }
}

fn result_limit(limit: Option<i32>) -> usize {
    limit
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| LIMITS.contains(n))
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
}

#[uniffi::export]
impl MobileCatalog {
    /// Read committed text batches without declaring the catalogue complete.
    /// # Errors
    /// Returns the same failure as strict search if reconciliation failed.
    #[uniffi::method(default(limit=None))]
    pub fn search_available(
        &self,
        query: &str,
        limit: Option<i32>,
    ) -> Result<Vec<RankedHit>, VaultError> {
        if self.state() != IndexState::Loading {
            return self.search(query, limit);
        }
        if self.search_revision() == 0 {
            return Ok(Vec::new());
        }
        let limit = result_limit(limit);
        let root = self.index.root();
        let mut requested = limit;
        loop {
            let mut hits = self.index.search_text(query, requested);
            let exhausted = hits.len() < requested;
            self.exclude_pending(&root, &mut hits);
            if exhausted || hits.len() >= limit {
                hits.truncate(limit);
                return Ok(ranked_hits(&root, hits));
            }
            // Only widen a full page when pending edits displaced visible hits.
            requested = requested.saturating_mul(2);
        }
    }

    /// # Errors
    /// The caller must wait for the current snapshot before displaying results.
    #[uniffi::method(default(limit=None))]
    pub fn search(&self, query: &str, limit: Option<i32>) -> Result<Vec<RankedHit>, VaultError> {
        self.defer_verification();
        match self.state() {
            IndexState::Empty => return Ok(Vec::new()),
            IndexState::Ready => {}
            IndexState::Error if self.cache_busy() => return Err(VaultError::CacheBusy),
            _ => return Err(VaultError::Unavailable),
        }
        Ok(ranked_hits(
            &self.index.root(),
            self.index.search_text(query, result_limit(limit)),
        ))
    }
}

pub use datalith_vault::search::names::folded;
use datalith_vault::search::{DEFAULT_SEARCH_LIMIT, names};

fn name_and_path(file: &Entry) -> Option<(&str, &str)> {
    (file.readable || file.icon == "image").then_some((&file.title, &file.path))
}

/// Search the current file tree without waiting for the text index.
#[uniffi::export]
#[must_use]
pub fn search_names(entries: &[Entry], query: &str) -> Vec<Entry> {
    names::search_names(entries, query, name_and_path)
}

/// Sort once per tree. A result refers to positions in that exact snapshot.
#[derive(uniffi::Object)]
pub struct NameIndex(names::NameIndex);

#[derive(uniffi::Object)]
pub struct NameMatches(Vec<u32>);

#[uniffi::export]
impl NameIndex {
    #[uniffi::constructor]
    #[must_use]
    pub fn new(entries: &[Entry]) -> Self {
        Self(names::NameIndex::new(entries, name_and_path))
    }

    #[must_use]
    pub fn find(&self, query: &str) -> std::sync::Arc<NameMatches> {
        std::sync::Arc::new(NameMatches(self.0.find(query)))
    }
}

#[uniffi::export]
impl NameMatches {
    #[must_use]
    pub fn count(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn indices(&self, offset: u32, count: u32) -> Vec<u32> {
        self.0
            .iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(count.min(128)).unwrap_or_default())
            .copied()
            .collect()
    }
}

#[derive(uniffi::Record)]
pub struct SearchExcerpt {
    pub text: String,
    pub highlights: Vec<MatchRange>,
}

fn native_ranges(text: &str, ranges: &[std::ops::Range<usize>]) -> Vec<MatchRange> {
    let offset = |end| u32::try_from(text.get(..end)?.encode_utf16().count()).ok();
    ranges
        .iter()
        .filter_map(|range| {
            Some(MatchRange {
                start: offset(range.start)?,
                end: offset(range.end)?,
            })
        })
        .collect()
}

/// Leave the raw snippet intact for passage navigation.
#[uniffi::export]
#[must_use]
pub fn readable_search_excerpt(raw: &str, icon: &str, terms: &[String]) -> SearchExcerpt {
    let (text, ranges) = datalith_vault::search::excerpt::readable(raw, icon, terms);
    SearchExcerpt {
        highlights: native_ranges(&text, &ranges),
        text,
    }
}

#[derive(uniffi::Record)]
pub struct SearchCandidate {
    pub path: String,
    pub ranked: bool,
}

#[derive(Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchPosition {
    pub previous: Option<u32>,
    pub incoming: Option<u32>,
}

/// Inputs are restricted to the current file listing. Keep provisional names
/// in reading order, replace superseded hits and append new paths in rank order.
/// Pass an empty previous list for a final ranking.
#[uniffi::export]
#[must_use]
pub fn merge_search_results(
    previous: &[SearchCandidate],
    incoming: &[String],
    ranked: bool,
) -> Vec<SearchPosition> {
    use std::collections::{HashMap, HashSet};
    let mut fresh = HashMap::new();
    for (index, path) in (0u32..).zip(incoming) {
        fresh.entry(path).or_insert(index);
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for (index, old) in (0u32..).zip(previous) {
        if !seen.insert(&old.path) {
            continue;
        }
        let next = fresh.remove(&old.path);
        if !ranked || !old.ranked || next.is_some() {
            rows.push(SearchPosition {
                previous: Some(index),
                incoming: next.filter(|_| ranked),
            });
        }
    }
    for path in incoming {
        if let Some(index) = fresh.remove(path) {
            rows.push(SearchPosition {
                previous: None,
                incoming: Some(index),
            });
        }
    }
    rows
}

fn ranked_hits(
    root: &std::path::Path,
    hits: Vec<datalith_vault::search::SearchHit>,
) -> Vec<RankedHit> {
    let visible: Vec<_> = hits
        .into_iter()
        .filter_map(|hit| {
            let path = hit.path.strip_prefix(root).ok()?.to_str()?.to_owned();
            Some((path, hit))
        })
        .collect();
    let best = visible
        .iter()
        .map(|(_, hit)| hit.score)
        .fold(0.0_f32, f32::max);
    visible
        .into_iter()
        .map(|(path, hit)| {
            let highlights = native_ranges(&hit.snippet, &hit.highlights);
            RankedHit {
                item: entry(path, false),
                score: hit.score,
                display_score: display_score(hit.score, best),
                snippet: hit.snippet,
                highlights,
            }
        })
        .collect()
}

fn display_score(score: f32, best: f32) -> u32 {
    if score >= best {
        return 100;
    }
    if best <= 0.0 || !score.is_finite() {
        return 1;
    }
    // Both bounds are exactly representable in f32.
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let relative = (100.0 * (score / best)).round().clamp(1.0, 100.0) as u32;
    relative
}

#[cfg(test)]
mod tests {
    use super::{display_score, ranked_hits, search_names};

    #[test]
    fn first_letter_ranks_openable_names_and_keeps_both_paths() {
        let files = crate::file_tree(
            [
                "Bee.md",
                "Zoo/E\u{301}cole.md",
                "A/École.md",
                "Bee-echo.md",
                "E/Log.md",
                "Empty.bin",
            ]
            .map(str::to_owned)
            .into(),
            vec!["Early".into()],
        );
        assert!(search_names(&files, " ").is_empty());
        for query in ["e", " É "] {
            let paths: Vec<_> = search_names(&files, query)
                .into_iter()
                .map(|f| f.path)
                .collect();
            assert_eq!(
                paths,
                ["A/École.md", "Zoo/E\u{301}cole.md", "Bee-echo.md", "Bee.md"]
            );
        }
    }

    #[test]
    fn pages_match_whole_tree_order_and_stay_independent() {
        let entries = crate::file_tree(
            (0..4000).map(|i| format!("Group{i}/École.md")).collect(),
            vec![],
        );
        let index = super::NameIndex::new(&entries);
        let matches = index.find("e");
        assert_eq!(index.find("  ").count(), 0);
        assert_eq!(matches.count(), 4000);
        assert_eq!(matches.indices(3998, 64).len(), 2);
        assert_eq!(matches.indices(u32::MAX, 10), Vec::<u32>::new());
        let paths: Vec<_> = (0..4000)
            .step_by(64)
            .flat_map(|offset| matches.indices(offset, 64))
            .filter_map(|i| entries.get(usize::try_from(i).ok()?))
            .map(|entry| &entry.path)
            .collect();
        let whole = search_names(&entries, "É");
        assert_eq!(paths, whole.iter().map(|e| &e.path).collect::<Vec<_>>());
    }

    #[test]
    fn only_visible_hits_set_the_scale() {
        let hit = |path: &str, score| datalith_vault::search::SearchHit {
            path: path.into(),
            score,
            snippet: String::new(),
            highlights: Vec::new(),
        };
        let results = ranked_hits(
            std::path::Path::new("new"),
            vec![
                hit("old/removed.md", 100.0),
                hit("new/one.md", 4.0),
                hit("new/two.md", 1.0),
            ],
        );
        assert_eq!(
            results
                .iter()
                .map(|hit| hit.display_score)
                .collect::<Vec<_>>(),
            [100, 25]
        );
    }

    #[test]
    fn scores_are_relative_and_bounded() {
        assert_eq!(display_score(1.12, 1.12), 100);
        assert_eq!(display_score(0.56, 1.12), 50);
        assert_eq!(display_score(2.0, 3.0), 67);
        assert_eq!(display_score(0.001, 4.0), 1);
        assert_eq!(display_score(0.0, 0.0), 100);
        assert_eq!(display_score(4.0, 3.0), 100);
    }

    #[test]
    fn cleaned_highlights_cover_complete_utf16_scalars_and_combining_marks() {
        use super::{MatchRange, readable_search_excerpt};
        let result = readable_search_excerpt(
            "## 🌿 **Été**\tE\u{301}te\u{301} [[X|été]]",
            "note",
            &["ETE".into(), "é".into(), "🌿".into(), String::new()],
        );
        assert_eq!(result.text, "🌿 Été E\u{301}te\u{301} été");
        assert_eq!(
            result.highlights,
            [
                MatchRange { start: 0, end: 2 },
                MatchRange { start: 3, end: 6 },
                MatchRange { start: 7, end: 12 },
                MatchRange { start: 13, end: 16 },
            ]
        );
    }

    #[test]
    fn partial_hits_replace_names_in_place_and_drop_superseded_hits() {
        use super::{SearchCandidate, SearchPosition, merge_search_results};
        let row = |path: &str, ranked| SearchCandidate {
            path: path.into(),
            ranked,
        };
        let pos = |previous, incoming| SearchPosition { previous, incoming };
        let old = [
            row("A", false),
            row("B", false),
            row("C", true),
            row("A", false),
            row("D", true),
        ];
        let next = ["D", "E", "A", "A", "F", "E"].map(String::from);
        assert_eq!(
            merge_search_results(&old, &next, true),
            [
                pos(Some(0), Some(2)),
                pos(Some(1), None),
                pos(Some(4), Some(0)),
                pos(None, Some(1)),
                pos(None, Some(4)),
            ]
        );
        assert_eq!(
            merge_search_results(&old, &[], true),
            [pos(Some(0), None), pos(Some(1), None)]
        );
        assert_eq!(
            merge_search_results(&old, &next, false),
            [
                pos(Some(0), None),
                pos(Some(1), None),
                pos(Some(2), None),
                pos(Some(4), None),
                pos(None, Some(1)),
                pos(None, Some(4)),
            ]
        );
        assert_eq!(
            merge_search_results(&[], &next, true),
            [
                pos(None, Some(0)),
                pos(None, Some(1)),
                pos(None, Some(2)),
                pos(None, Some(4)),
            ]
        );
    }
}
