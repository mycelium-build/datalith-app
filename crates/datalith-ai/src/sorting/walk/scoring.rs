//! Pure probability and threshold policy for interpreting decision-model [`Choice`]s.

use crate::common::decision::Choice;
use crate::sorting::state::Candidate;

use super::types::SortCandidate;

/// Relative margin `|p1 - p2| / (p1 + p2)` below which a step is treated as a coin flip:
/// `{stay, enter:*}` ties resolve downward, any other tie ends `Undecided`.
const TIE_MARGIN: f64 = 0.05;
/// Relative margin `(p1 - p2) / (p1 + p2)` below which a branch point expands a second beam branch.
const BEAM_SPLIT_MARGIN: f64 = 0.20;

/// Convert option probabilities (or selected option) into ranked destination folder candidates.
pub(super) fn candidates_from_choice(
    candidates: &[Candidate],
    choice: &Choice,
) -> Vec<SortCandidate> {
    let ranked = ranked_probabilities(choice);
    if !ranked.is_empty() {
        return ranked
            .into_iter()
            .filter_map(|(id, score)| {
                let candidate = candidates.iter().find(|item| item.id == id)?;
                Some(SortCandidate {
                    folder: candidate.folder.clone(),
                    confidence: score,
                })
            })
            .collect();
    }
    choice
        .selected
        .as_deref()
        .and_then(|id| candidates.iter().find(|item| item.id == id))
        .map_or_default(|candidate| {
            vec![SortCandidate {
                folder: candidate.folder.clone(),
                confidence: choice.confidence.unwrap_or(0.0),
            }]
        })
}

/// Decide whether a step's top two options are close enough to expand a beam,
/// using the scale-invariant relative margin `(p1 - p2) / (p1 + p2)`.
pub(super) fn beam_split<'c>(
    choice: &Choice,
    candidates: &'c [Candidate],
) -> Option<(&'c Candidate, &'c Candidate)> {
    let ranked = ranked_probabilities(choice);
    let [(first_id, p1), (second_id, p2), ..] = ranked.as_slice() else {
        return None;
    };
    if relative_margin(*p1, *p2).is_none_or(|margin| margin >= BEAM_SPLIT_MARGIN) {
        return None;
    }
    let first = candidates.iter().find(|item| item.id == *first_id)?;
    let second = candidates.iter().find(|item| item.id == *second_id)?;
    Some((first, second))
}

/// Check that `choice` has a decisive winning margin (at least `TIE_MARGIN`).
pub(super) fn passes_confidence_gate(choice: &Choice) -> bool {
    let ranked = ranked_probabilities(choice);
    let [(_, p1), (_, p2), ..] = ranked.as_slice() else {
        return true;
    };
    relative_margin(*p1, *p2).is_some_and(|margin| margin >= TIE_MARGIN)
}

/// Resolve a near-tie between `stay` and the top `enter:*` option downward.
/// Handles both directions symmetrically whenever `{stay, enter:*}` are the top two
/// options within `TIE_MARGIN`.
pub(super) fn break_stay_tie<'c>(
    choice: &Choice,
    candidates: &'c [Candidate],
) -> Option<&'c Candidate> {
    let ranked = ranked_probabilities(choice);
    let [(first_id, p1), (second_id, p2), ..] = ranked.as_slice() else {
        return None;
    };
    let enter_id = match (*first_id, *second_id) {
        ("stay", enter) | (enter, "stay") if enter.starts_with("enter:") => enter,
        _ => return None,
    };
    if relative_margin(*p1, *p2).is_none_or(|margin| margin >= TIE_MARGIN) {
        return None;
    }
    candidates.iter().find(|item| item.id == enter_id)
}

/// Scale-invariant margin `|left - right| / (left + right)` for two probabilities.
fn relative_margin(left: f64, right: f64) -> Option<f64> {
    let sum = left + right;
    (sum > 0.0).then(|| (left - right).abs() / sum)
}

/// The option the model leaned toward.
pub(super) fn preferred(choice: &Choice) -> Option<String> {
    choice.selected.clone().or_else(|| {
        ranked_probabilities(choice)
            .first()
            .map(|(id, _)| (*id).to_string())
    })
}

/// The score the confidence gate compares.
pub(super) fn gate_score(choice: &Choice) -> Option<f64> {
    choice.confidence.or_else(|| {
        let selected = preferred(choice)?;
        choice.probabilities.as_ref()?.get(&selected).copied()
    })
}

/// Option probabilities sorted descending by score.
fn ranked_probabilities(choice: &Choice) -> Vec<(&str, f64)> {
    let Some(probabilities) = choice.probabilities.as_ref() else {
        return Vec::new();
    };
    let mut ranked: Vec<(&str, f64)> = probabilities
        .iter()
        .map(|(id, score)| (id.as_str(), *score))
        .collect();
    ranked.sort_by(|left, right| right.1.total_cmp(&left.1));
    ranked
}
