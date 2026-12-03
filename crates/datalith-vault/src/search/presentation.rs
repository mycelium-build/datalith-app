//! How search results are presented: the rules the desktop palette and Datalith Native share
//! (moved from the desktop's `palette.rs`).
//!
//! The query is trimmed; nothing is searched under [`MIN_QUERY_BYTES`]. Each hit's score is a
//! label with two decimals and a tier by its ratio to the best score of the list.

/// Fewer bytes than this, trimmed, and nothing is searched.
pub const MIN_QUERY_BYTES: usize = 3;
/// A score at least this share of the best one is [`ScoreTier::High`].
pub const SCORE_HIGH_RATIO: f32 = 0.66;
/// A score at least this share of the best one is [`ScoreTier::Medium`].
pub const SCORE_MEDIUM_RATIO: f32 = 0.33;

/// The hint shown with an empty query.
pub const HINT_EMPTY: &str = "Start typing to search your vault";
/// The hint shown under [`MIN_QUERY_BYTES`].
pub const HINT_TOO_SHORT: &str = "Keep typing to search";
/// The hint shown when a search found nothing.
pub const HINT_NO_MATCH: &str = "No files match your query";

/// What the body shows instead of results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hint {
    Empty,
    TooShort,
    NoMatch,
}

impl Hint {
    /// The desktop's words.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Empty => HINT_EMPTY,
            Self::TooShort => HINT_TOO_SHORT,
            Self::NoMatch => HINT_NO_MATCH,
        }
    }
}

/// The query as it is searched: trimmed, or `None` when it is too short to search.
#[must_use]
pub fn searchable(query: &str) -> Option<&str> {
    let query = query.trim();
    (query.len() >= MIN_QUERY_BYTES).then_some(query)
}

/// The hint for `query` whose search found `has_results`, or `None` when the results show.
#[must_use]
pub fn hint(query: &str, has_results: bool) -> Option<Hint> {
    let query = query.trim();
    if query.is_empty() {
        Some(Hint::Empty)
    } else if query.len() < MIN_QUERY_BYTES {
        Some(Hint::TooShort)
    } else if has_results {
        None
    } else {
        Some(Hint::NoMatch)
    }
}

/// A score's tint: success, warning, info on the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScoreTier {
    High,
    Medium,
    Low,
}

/// The tier of `score` among results whose best score is `best`.
#[must_use]
pub fn score_tier(score: f32, best: f32) -> ScoreTier {
    let ratio = if best > 0.0 {
        (score / best).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if ratio >= SCORE_HIGH_RATIO {
        ScoreTier::High
    } else if ratio >= SCORE_MEDIUM_RATIO {
        ScoreTier::Medium
    } else {
        ScoreTier::Low
    }
}

/// The best score of a list of results.
#[must_use]
pub fn best_score(scores: impl IntoIterator<Item = f32>) -> f32 {
    scores.into_iter().fold(0.0_f32, f32::max)
}

/// The score's badge.
#[must_use]
pub fn score_label(score: f32) -> String {
    format!("{score:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_follow_the_trimmed_query() {
        assert_eq!(hint("  ", false), Some(Hint::Empty));
        assert_eq!(hint("ab ", false), Some(Hint::TooShort));
        assert_eq!(hint("abc", false), Some(Hint::NoMatch));
        assert_eq!(hint("abc", true), None);
        assert_eq!(searchable(" é "), None);
        assert_eq!(searchable(" éa "), Some("éa"));
    }

    #[test]
    fn tiers_by_ratio_to_the_best() {
        assert_eq!(score_tier(10.0, 10.0), ScoreTier::High);
        assert_eq!(score_tier(6.7, 10.0), ScoreTier::High);
        assert_eq!(score_tier(3.4, 10.0), ScoreTier::Medium);
        assert_eq!(score_tier(3.2, 10.0), ScoreTier::Low);
        assert_eq!(score_tier(1.0, 0.0), ScoreTier::Low);
        assert_eq!(score_label(26.1049), "26.10");
    }
}
