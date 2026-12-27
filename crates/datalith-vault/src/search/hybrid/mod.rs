//! Weighted Reciprocal Rank Fusion (RRF) combining full-text and semantic search hits.

use std::collections::HashMap;
use std::path::PathBuf;

use conv::ConvUtil as _;

use super::SearchHit;

/// Standard RRF rank damping constant.
const RRF_K: f64 = 60.0;
/// Scales a #1 rank in both lists to `1.00` so badges remain readable while preserving exact RRF order.
const RRF_DISPLAY_SCALE: f64 = RRF_K + 1.0;

struct FusedEntry {
    hit: SearchHit,
    from_text: bool,
    rrf_score: f64,
}

/// Fuse full-text and semantic ranked lists using weighted Reciprocal Rank Fusion.
///
/// `semantic_weight` is clamped to `0.0..=1.0`:
/// - `0.0` = full text (returns `text_hits` directly)
/// - `1.0` = full semantic (returns `semantic_hits` directly)
/// - values in between weight the RRF contribution of each list proportionally.
#[must_use]
pub fn fuse(
    mut text_hits: Vec<SearchHit>,
    mut semantic_hits: Vec<SearchHit>,
    semantic_weight: f32,
    limit: usize,
) -> Vec<SearchHit> {
    if limit == 0 {
        return Vec::new();
    }
    let w = f64::from(semantic_weight.clamp(0.0, 1.0));
    if w <= 0.0 {
        text_hits.truncate(limit);
        return text_hits;
    }
    if w >= 1.0 {
        semantic_hits.truncate(limit);
        return semantic_hits;
    }

    let text_weight = 1.0 - w;
    let mut combined: HashMap<PathBuf, FusedEntry> =
        HashMap::with_capacity(text_hits.len().saturating_add(semantic_hits.len()));

    for (index, hit) in text_hits.into_iter().enumerate() {
        let rank = rank_f64(index);
        let contrib = text_weight / (RRF_K + rank);
        combined.insert(
            hit.path.clone(),
            FusedEntry {
                hit,
                from_text: true,
                rrf_score: contrib,
            },
        );
    }

    for (index, hit) in semantic_hits.into_iter().enumerate() {
        let rank = rank_f64(index);
        let contrib = w / (RRF_K + rank);
        combined
            .entry(hit.path.clone())
            .and_modify(|entry| {
                entry.rrf_score += contrib;
                // Keep the text hit's highlighted snippet if present; otherwise use semantic snippet.
                if !entry.from_text {
                    entry.hit.snippet.clone_from(&hit.snippet);
                }
            })
            .or_insert(FusedEntry {
                hit,
                from_text: false,
                rrf_score: contrib,
            });
    }

    let mut ranked: Vec<FusedEntry> = combined.into_values().collect();
    ranked.sort_by(|left, right| {
        right
            .rrf_score
            .total_cmp(&left.rrf_score)
            .then_with(|| left.hit.path.cmp(&right.hit.path))
    });
    ranked.truncate(limit);

    ranked
        .into_iter()
        .map(|mut entry| {
            let scaled = (entry.rrf_score * RRF_DISPLAY_SCALE).clamp(0.0, 1.0);
            entry.hit.score = scaled.approx_as::<f32>().unwrap_or(0.0);
            entry.hit
        })
        .collect()
}

fn rank_f64(zero_based: usize) -> f64 {
    let one_based = zero_based.saturating_add(1);
    u32::try_from(one_based).map_or_else(|_| f64::from(u32::MAX), f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(name: &str, score: f32, snippet: &str, highlighted: bool) -> SearchHit {
        SearchHit {
            path: PathBuf::from(name),
            score,
            snippet: snippet.to_string(),
            highlights: if highlighted {
                std::iter::once(0..4).collect()
            } else {
                Vec::new()
            },
        }
    }

    #[test]
    fn weight_zero_returns_text_order_and_weight_one_returns_semantic_order() {
        let text = vec![
            hit("a.md", 10.0, "text a", true),
            hit("b.md", 5.0, "text b", true),
        ];
        let sem = vec![
            hit("b.md", 0.9, "sem b", false),
            hit("c.md", 0.8, "sem c", false),
        ];

        let pure_text = fuse(text.clone(), sem.clone(), 0.0, 10);
        let text_paths: Vec<_> = pure_text.iter().map(|h| h.path.clone()).collect();
        assert_eq!(
            text_paths,
            vec![PathBuf::from("a.md"), PathBuf::from("b.md")]
        );

        let pure_sem = fuse(text, sem, 1.0, 10);
        let sem_paths: Vec<_> = pure_sem.iter().map(|h| h.path.clone()).collect();
        assert_eq!(
            sem_paths,
            vec![PathBuf::from("b.md"), PathBuf::from("c.md")]
        );
    }

    #[test]
    fn balanced_hybrid_boosts_documents_present_in_both_and_keeps_text_highlights() {
        let text = vec![
            hit("only_text.md", 12.0, "keyword match", true),
            hit("both.md", 8.0, "both match", true),
        ];
        let sem = vec![
            hit("only_sem.md", 0.95, "semantic snippet", false),
            hit("both.md", 0.90, "semantic both", false),
        ];

        let fused = fuse(text, sem, 0.5, 10);
        assert_eq!(fused[0].path, PathBuf::from("both.md"));
        assert_eq!(fused[0].snippet, "both match");
        assert_eq!(fused[0].highlights.len(), 1);
        assert_eq!(fused[0].highlights[0], 0..4);
        assert!(fused[0].score > fused[1].score);
    }

    #[test]
    fn respects_limit() {
        let text = vec![hit("a.md", 5.0, "a", false), hit("b.md", 4.0, "b", false)];
        let sem = vec![hit("c.md", 0.9, "c", false), hit("d.md", 0.8, "d", false)];
        assert_eq!(fuse(text, sem, 0.5, 2).len(), 2);
    }
}
