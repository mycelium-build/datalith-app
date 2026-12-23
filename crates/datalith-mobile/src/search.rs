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
        match self.state() {
            IndexState::Empty => return Ok(Vec::new()),
            IndexState::Ready => {}
            _ => return Err(VaultError::Unavailable),
        }
        let root = self.index.root();
        let hits = self.index.search(query);
        let best = hits.iter().map(|hit| hit.score).fold(0.0_f32, f32::max);
        Ok(hits
            .into_iter()
            .filter_map(|hit| {
                let path = hit.path.strip_prefix(&root).ok()?.to_str()?.to_owned();
                let offset =
                    |end| u32::try_from(hit.snippet.get(..end)?.encode_utf16().count()).ok();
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
                Some(RankedHit {
                    item: entry(path, false),
                    score: hit.score,
                    display_score: display_score(hit.score, best),
                    snippet: hit.snippet,
                    highlights,
                })
            })
            .collect())
    }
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
    use super::display_score;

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
