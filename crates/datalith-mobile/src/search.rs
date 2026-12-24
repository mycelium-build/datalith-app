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

fn folded(text: &str) -> String {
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
        let rank = if name.starts_with(&needle) {
            0
        } else if !name.contains(&needle) {
            continue;
        } else if name.char_indices().any(|(i, c)| {
            !c.is_alphanumeric()
                && name
                    .get(i.saturating_add(c.len_utf8())..)
                    .is_some_and(|tail| tail.starts_with(&needle))
        }) {
            1
        } else {
            2
        };
        matches.push((rank, name, file));
    }
    matches.sort_unstable_by(|a, b| (a.0, &a.1, &a.2.path).cmp(&(b.0, &b.1, &b.2.path)));
    matches
        .into_iter()
        .map(|(_, _, file)| file.clone())
        .collect()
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
