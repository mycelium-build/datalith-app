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
        Ok(self
            .index
            .search(query)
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
                    snippet: hit.snippet,
                    highlights,
                })
            })
            .collect())
    }
}
