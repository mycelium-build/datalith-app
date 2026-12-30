//! Ranked desktop results. Both native text APIs address UTF-16 code units.
use crate::{Entry, IndexState, MobileCatalog, VaultError, files::entry};

#[derive(Debug, uniffi::Record)]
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

#[uniffi::export]
impl MobileCatalog {
    /// Read committed text batches without declaring the catalogue complete.
    /// # Errors
    /// Returns the same failure as strict search if reconciliation failed.
    pub fn search_available(&self, query: &str) -> Result<Vec<RankedHit>, VaultError> {
        if self.state() != IndexState::Loading {
            return self.search(query);
        }
        if self.search_revision() == 0 {
            return Ok(Vec::new());
        }
        let mut hits = ranked_hits(&self.index.root(), self.index.search(query));
        self.exclude_pending(&mut hits);
        Ok(hits)
    }

    /// # Errors
    /// The caller must wait for the current snapshot before displaying results.
    pub fn search(&self, query: &str) -> Result<Vec<RankedHit>, VaultError> {
        self.defer_verification();
        match self.state() {
            IndexState::Empty => return Ok(Vec::new()),
            IndexState::Ready => {}
            IndexState::Error if self.cache_busy() => return Err(VaultError::CacheBusy),
            _ => return Err(VaultError::Unavailable),
        }
        Ok(ranked_hits(&self.index.root(), self.index.search(query)))
    }
}

#[must_use]
pub fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let classes = icu_normalizer::properties::CanonicalCombiningClassMap::new();
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize_iter(text.chars())
        .filter(|&ch| classes.get_u8(ch) == 0)
        .flat_map(char::to_lowercase)
        .collect()
}

fn rank(name: &str, needle: &str) -> Option<u8> {
    if name.starts_with(needle) {
        Some(0)
    } else if !name.contains(needle) {
        None
    } else if name.char_indices().any(|(i, c)| {
        !c.is_alphanumeric()
            && name
                .get(i.saturating_add(c.len_utf8())..)
                .is_some_and(|tail| tail.starts_with(needle))
    }) {
        Some(1)
    } else {
        Some(2)
    }
}

/// Search the current file tree without waiting for the text index.
#[uniffi::export]
#[must_use]
pub fn search_names(entries: &[Entry], query: &str) -> Vec<Entry> {
    let needle = folded(query.trim());
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for file in entries {
        if !file.readable && file.icon != "image" {
            continue;
        }
        let name = folded(&file.title);
        if let Some(rank) = rank(&name, &needle) {
            matches.push((rank, name, file));
        }
    }
    matches.sort_unstable_by(|a, b| (a.0, &a.1, &a.2.path).cmp(&(b.0, &b.1, &b.2.path)));
    matches
        .into_iter()
        .map(|(_, _, file)| file.clone())
        .collect()
}

/// Sort once per tree. A result refers to positions in that exact snapshot.
#[derive(uniffi::Object)]
pub struct NameIndex(Vec<(String, u32)>);

#[derive(uniffi::Object)]
pub struct NameMatches(Vec<u32>);

#[uniffi::export]
impl NameIndex {
    #[uniffi::constructor]
    #[must_use]
    pub fn new(entries: &[Entry]) -> Self {
        let mut names: Vec<_> = (0u32..)
            .zip(entries)
            .filter(|(_, file)| file.readable || file.icon == "image")
            .map(|(index, file)| (folded(&file.title), &file.path, index))
            .collect();
        names.sort_unstable();
        Self(names.into_iter().map(|(name, _, i)| (name, i)).collect())
    }

    #[must_use]
    pub fn find(&self, query: &str) -> std::sync::Arc<NameMatches> {
        let needle = folded(query.trim());
        let mut start = Vec::new();
        let mut word = Vec::new();
        let mut rest = Vec::new();
        if !needle.is_empty() {
            for (name, index) in &self.0 {
                match rank(name, &needle) {
                    Some(0) => start.push(*index),
                    Some(1) => word.push(*index),
                    Some(_) => rest.push(*index),
                    None => {}
                }
            }
        }
        start.extend(word);
        start.extend(rest);
        std::sync::Arc::new(NameMatches(start))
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
            let offset = |end| u32::try_from(hit.snippet.get(..end)?.encode_utf16().count()).ok();
            let highlights = hit
                .highlights
                .iter()
                .filter_map(|range| {
                    Some(MatchRange {
                        start: offset(range.start)?,
                        end: offset(range.end)?,
                    })
                })
                .collect();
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
}
