//! Walk:
//! probability-aware tree navigation with conditional branching,
//! head-to-head leaf verification,
//! and branching-factor-aware confidence gating.

mod scoring;
mod types;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use datalith_vault::source;

use crate::common::decision::{Choice, DecisionModel};
use crate::sorting::state::{Candidate, StateContext};

use scoring::{
    branch_split, break_stay_tie, candidates_from_choice, gate_score, passes_confidence_gate,
    preferred,
};

pub use types::*;

/// Walk the folder tree, one model call per branch point,
/// expanding conditional branches on close splits and settling distinct leaves head-to-head.
///
/// # Errors
///
/// Returns an error for operational failures:
/// the root or note is missing,
/// the note lies outside the root,
/// folders cannot be read,
/// or a model call fails.
/// Guards end the walk with [`SortOutcome::Undecided`] instead.
pub fn sort_walk(
    request: &SortRequest<'_>,
    settings: &SortSettings,
    model: &dyn DecisionModel,
) -> Result<SortOutcome> {
    SortSettings::new(
        settings.max_depth,
        settings.branch_depth,
        settings.branch_margin,
        settings.extra_instructions.clone(),
    )
    .context("Invalid sorting settings")?;
    let root = source::canonicalize(request.root)
        .with_context(|| format!("Sort root {} is unavailable", request.root.display()))?;
    let note = source::canonicalize(request.note)
        .with_context(|| format!("Note {} is unavailable", request.note.display()))?;
    ensure!(
        note.starts_with(&root),
        "The note {} lies outside the sort root {}",
        note.display(),
        root.display()
    );
    datalith_vault::path::visible_relative_path(
        &source::canonicalize(&request.catalog.root())?,
        &note,
    )?;
    ensure!(
        source::is_file(&note),
        "The note {} is not a file",
        note.display()
    );

    let state = StateContext::new(
        request.catalog,
        &root,
        request.purposes,
        &note,
        settings.extra_instructions.as_deref(),
    )?;
    let ctx = WalkContext {
        root: &root,
        note: &note,
        settings,
        model,
        state,
    };

    ctx.walk_from(root.clone(), Vec::new(), settings.branch_depth)
}

/// Shared immutable context and pre-rendered note state for one walk.
struct WalkContext<'a> {
    root: &'a Path,
    note: &'a Path,
    settings: &'a SortSettings,
    model: &'a dyn DecisionModel,
    state: StateContext<'a>,
}

/// Result of checking a model's [`Choice`] against the confidence gate.
enum Settled<'a> {
    Pick(&'a Candidate),
    Undecided(Undecided),
}

/// Result of applying one chosen branch step (`stay` or `enter:<folder>`).
enum StepOutcome {
    Done(SortOutcome),
    Descend(PathBuf, Vec<TraceStep>),
}

impl WalkContext<'_> {
    /// Walk starting from `current` with an existing `trace`.
    /// When `remaining_splits > 0`, a close split expands both top options with
    /// `remaining_splits - 1` and settles distinct leaves head-to-head.
    fn walk_from(
        &self,
        mut current: PathBuf,
        mut trace: Vec<TraceStep>,
        remaining_splits: usize,
    ) -> Result<SortOutcome> {
        loop {
            let candidates = self.state.branch_candidates(&current)?;
            let choice = self.ask(&candidates)?;

            let candidate = if let Some(entered) = break_stay_tie(&choice, &candidates) {
                entered
            } else if remaining_splits > 0
                && let Some((first, second)) =
                    branch_split(&choice, &candidates, self.settings.branch_margin)
            {
                return self.resolve_branch_split(
                    &current,
                    &trace,
                    &candidates,
                    &choice,
                    first,
                    second,
                    remaining_splits.saturating_sub(1),
                );
            } else {
                match self.settle(&candidates, &choice, &current, &trace)? {
                    Settled::Pick(candidate) => candidate,
                    Settled::Undecided(undecided) => return Ok(SortOutcome::Undecided(undecided)),
                }
            };

            match self.advance(&current, trace, candidate, &choice, &candidates)? {
                StepOutcome::Done(outcome) => return Ok(outcome),
                StepOutcome::Descend(next, next_trace) => {
                    current = next;
                    trace = next_trace;
                }
            }
        }
    }

    /// Expand the top two options at a close split, then compare distinct settled folders via `ask`.
    #[allow(clippy::too_many_arguments)]
    fn resolve_branch_split(
        &self,
        current: &Path,
        prefix_trace: &[TraceStep],
        candidates: &[Candidate],
        split_choice: &Choice,
        first_candidate: &Candidate,
        second_candidate: &Candidate,
        child_splits: usize,
    ) -> Result<SortOutcome> {
        let first = self.expand_branch(
            current,
            prefix_trace,
            candidates,
            split_choice,
            first_candidate,
            child_splits,
        )?;
        let second = self.expand_branch(
            current,
            prefix_trace,
            candidates,
            split_choice,
            second_candidate,
            child_splits,
        )?;
        let split_at = PathBuf::from(self.state.vault_relative(current)?);
        let branches = vec![first.clone(), second.clone()];

        let (outcome, comparison) = match (first, second) {
            (SortOutcome::Plan(plan_a), SortOutcome::Plan(plan_b)) => {
                if plan_a.destination == plan_b.destination {
                    (SortOutcome::Plan(plan_a), None)
                } else {
                    let leaf_candidates = [
                        self.state
                            .folder_candidate(plan_a.destination.parent().unwrap_or(self.root))?,
                        self.state
                            .folder_candidate(plan_b.destination.parent().unwrap_or(self.root))?,
                    ];
                    let [cand_a, _] = &leaf_candidates;
                    let final_choice = self.ask(&leaf_candidates)?;
                    let winner = match self.settle(
                        &leaf_candidates,
                        &final_choice,
                        current,
                        prefix_trace,
                    )? {
                        Settled::Pick(picked) if picked.id == cand_a.id => {
                            SortOutcome::Plan(plan_a)
                        }
                        Settled::Pick(_) => SortOutcome::Plan(plan_b),
                        Settled::Undecided(undecided) => SortOutcome::Undecided(undecided),
                    };
                    (winner, Some(final_choice))
                }
            }
            (SortOutcome::Plan(plan), SortOutcome::Undecided(_))
            | (SortOutcome::Undecided(_), SortOutcome::Plan(plan)) => {
                (SortOutcome::Plan(plan), None)
            }
            (SortOutcome::Undecided(_), SortOutcome::Undecided(_)) => (
                SortOutcome::Undecided(self.undecided(
                    current,
                    UndecidedReason::LowConfidence,
                    first_candidate.id.clone(),
                    candidates,
                    split_choice,
                    prefix_trace,
                )?),
                None,
            ),
        };

        Ok(with_branch(
            outcome,
            BranchTrace {
                split_at,
                branches,
                comparison,
            },
        ))
    }

    /// Follow one candidate (`stay` or `enter:<folder>`) with `remaining_splits` split budget.
    fn expand_branch(
        &self,
        current: &Path,
        prefix_trace: &[TraceStep],
        candidates: &[Candidate],
        split_choice: &Choice,
        candidate: &Candidate,
        remaining_splits: usize,
    ) -> Result<SortOutcome> {
        match self.advance(
            current,
            prefix_trace.to_vec(),
            candidate,
            split_choice,
            candidates,
        )? {
            StepOutcome::Done(outcome) => Ok(outcome),
            StepOutcome::Descend(next, trace) => self.walk_from(next, trace, remaining_splits),
        }
    }

    /// Ask the model to pick among `candidates`, skipping the model when only one exists.
    fn ask(&self, candidates: &[Candidate]) -> Result<Choice> {
        if let [only] = candidates {
            return Ok(Choice {
                selected: Some(only.id.clone()),
                probabilities: None,
                confidence: Some(1.0),
            });
        }
        self.model.choose(&self.state.question(candidates))
    }

    /// Validate that `choice` names a listed candidate and passes the confidence gate.
    fn settle<'c>(
        &self,
        candidates: &'c [Candidate],
        choice: &Choice,
        stopped_at: &Path,
        trace: &[TraceStep],
    ) -> Result<Settled<'c>> {
        let selected =
            preferred(choice).context("The model returned neither a choice nor probabilities")?;
        let candidate = candidates
            .iter()
            .find(|item| item.id == selected)
            .with_context(|| {
                format!("The model chose {selected}, which is not one of the listed options")
            })?;

        if !passes_confidence_gate(choice) {
            return Ok(Settled::Undecided(self.undecided(
                stopped_at,
                UndecidedReason::LowConfidence,
                selected,
                candidates,
                choice,
                trace,
            )?));
        }

        Ok(Settled::Pick(candidate))
    }

    /// Execute one branch step (`stay` or `enter:<folder>`), enforcing name clashes and `max_depth`.
    fn advance(
        &self,
        current: &Path,
        mut trace: Vec<TraceStep>,
        candidate: &Candidate,
        choice: &Choice,
        candidates: &[Candidate],
    ) -> Result<StepOutcome> {
        let outcome = option_id_to_outcome(&candidate.id)?;
        let step = TraceStep {
            folder: PathBuf::from(self.state.vault_relative(current)?),
            outcome: outcome.clone(),
            probabilities: choice.probabilities.clone(),
            confidence: choice.confidence,
        };
        match outcome {
            TraceOutcome::Stay => {
                let name = self.note.file_name().context("The note has no file name")?;
                let destination = current.join(name);
                if destination != self.note && source::exists(&destination) {
                    bail!(
                        "A file named {} already exists in {}",
                        Path::new(name).display(),
                        self.state.vault_relative(current)?
                    );
                }
                trace.push(step);
                Ok(StepOutcome::Done(SortOutcome::Plan(SortPlan {
                    note: self.note.to_path_buf(),
                    destination,
                    trace,
                    branch: None,
                })))
            }
            TraceOutcome::Enter(folder) => {
                if trace.len() >= self.settings.max_depth {
                    return Ok(StepOutcome::Done(SortOutcome::Undecided(self.undecided(
                        current,
                        UndecidedReason::DepthExceeded,
                        candidate.id.clone(),
                        candidates,
                        choice,
                        &trace,
                    )?)));
                }
                trace.push(step);
                Ok(StepOutcome::Descend(current.join(folder), trace))
            }
        }
    }

    /// Build an [`Undecided`] verdict with ranked destination candidates from `candidates` and `choice`.
    fn undecided(
        &self,
        stopped_at: &Path,
        reason: UndecidedReason,
        preferred: String,
        candidates: &[Candidate],
        choice: &Choice,
        trace: &[TraceStep],
    ) -> Result<Undecided> {
        Ok(Undecided {
            note: self.note.to_path_buf(),
            reason,
            stopped_at: PathBuf::from(self.state.vault_relative(stopped_at)?),
            preferred,
            confidence: gate_score(choice),
            candidates: candidates_from_choice(candidates, choice),
            trace: trace.to_vec(),
            branch: None,
        })
    }
}

/// Attach a [`BranchTrace`] to whichever outcome a branch split produced.
fn with_branch(mut outcome: SortOutcome, branch: BranchTrace) -> SortOutcome {
    match &mut outcome {
        SortOutcome::Plan(plan) => plan.branch = Some(Box::new(branch)),
        SortOutcome::Undecided(undecided) => undecided.branch = Some(Box::new(branch)),
    }
    outcome
}

fn option_id_to_outcome(id: &str) -> Result<TraceOutcome> {
    match id {
        "stay" => Ok(TraceOutcome::Stay),
        other => Ok(TraceOutcome::Enter(
            other
                .strip_prefix("enter:")
                .context("Internal: a listed option is neither stay nor an enter")?
                .to_string(),
        )),
    }
}
