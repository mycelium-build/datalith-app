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
    use super::{display_score, ranked_hits};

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
