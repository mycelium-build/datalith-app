//! The vault search of every app: one engine that matches names and
//! contents, its results ranked by score, and how a result shows its score
//! and the excerpt that matched.
use datalith_vault::VaultCatalog;
use datalith_vault::search::SearchHit;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, FontWeight, HighlightStyle, Hsla, IntoElement, ParentElement as _, Styled as _,
    StyledText, div,
};

/// Bytes a trimmed query needs before it is searched.
pub const MIN_QUERY_LEN: usize = 3;
const SCORE_HIGH_RATIO: f32 = 0.66;
const SCORE_MEDIUM_RATIO: f32 = 0.33;

/// Whether `query` is long enough to search.
#[must_use]
pub fn searchable(query: &str) -> bool {
    query.trim().len() >= MIN_QUERY_LEN
}

/// The files that match `query`, best first.
#[must_use]
pub fn run(catalog: Option<&VaultCatalog>, query: &str) -> Vec<SearchHit> {
    let query = query.trim();
    if !searchable(query) {
        return Vec::new();
    }
    catalog.map_or_default(|catalog| catalog.search(query))
}

/// The best score among `hits`, which the others are measured against.
#[must_use]
pub fn max_score(hits: &[SearchHit]) -> f32 {
    hits.iter().map(|hit| hit.score).fold(0.0_f32, f32::max)
}

/// What a list shows when it has no result to show: `None` once it has.
#[must_use]
pub fn hint(query: &str, found: bool) -> Option<&'static str> {
    let query = query.trim();
    if query.is_empty() {
        Some("Start typing to search your vault")
    } else if !searchable(query) {
        Some("Keep typing to search")
    } else if !found {
        Some("No files match your query")
    } else {
        None
    }
}

#[must_use]
pub fn score_label(score: f32) -> String {
    format!("{score:.2}")
}

/// Green for the best results, amber for the middle, blue for the rest.
#[must_use]
pub fn score_color(cx: &App, score: f32, max_score: f32) -> Hsla {
    let ratio = if max_score > 0.0 {
        (score / max_score).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if ratio >= SCORE_HIGH_RATIO {
        cx.theme().success
    } else if ratio >= SCORE_MEDIUM_RATIO {
        cx.theme().warning
    } else {
        cx.theme().info
    }
}

/// The score on a tinted badge in its color.
#[must_use]
pub fn score_badge(score: f32, color: Hsla) -> impl IntoElement {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .flex_shrink_0()
        .bg(color.opacity(0.15))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(score_label(score))
}

/// The excerpt of `hit`, its matching words marked.
#[must_use]
pub fn snippet(hit: &SearchHit, cx: &App) -> StyledText {
    let highlight = HighlightStyle {
        background_color: Some(cx.theme().warning.opacity(0.3)),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    StyledText::new(hit.snippet.clone()).with_highlights(
        hit.highlights
            .iter()
            .cloned()
            .map(|range| (range, highlight)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_queries_wait_for_a_third_byte() {
        assert!(!searchable(" ab "));
        assert!(searchable("abc"));
        assert_eq!(hint("", false), Some("Start typing to search your vault"));
        assert_eq!(hint("ab", false), Some("Keep typing to search"));
        assert_eq!(hint("abc", false), Some("No files match your query"));
        assert_eq!(hint("abc", true), None);
        assert!(run(None, "abc").is_empty());
    }

    #[test]
    fn the_best_score_is_the_highest() {
        let hit = |score| SearchHit {
            path: "a.md".into(),
            score,
            snippet: String::new(),
            highlights: Vec::new(),
        };
        assert!((max_score(&[hit(0.5), hit(2.0), hit(1.0)]) - 2.0).abs() < f32::EPSILON);
        assert!(max_score(&[]).abs() < f32::EPSILON);
        assert_eq!(score_label(1.234), "1.23");
    }
}
