//! Public types, bounds, and defaults for the folder walk.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};
use serde::Serialize;

use crate::common::decision::Choice;
use crate::sorting::purposes::Purposes;
use datalith_vault::VaultCatalog;

/// The shallowest walk cap.
pub const MIN_DEPTH: usize = 1;
/// The deepest walk cap: at most this many descents, so at most this many model calls per note.
pub const MAX_DEPTH: usize = 20;
/// The walk cap used when no file names one.
pub const DEFAULT_MAX_DEPTH: usize = 6;

/// Fewest nested branch splits allowed (0 = no branching, at most 2^0 = 1 path).
pub const MIN_BRANCH_DEPTH: usize = 0;
/// Most nested branch splits allowed (3 = at most 2^3 = 8 explored paths).
pub const MAX_BRANCH_DEPTH: usize = 3;
/// Default branch split depth (1 = at most 2^1 = 2 explored paths).
pub const DEFAULT_BRANCH_DEPTH: usize = 1;

/// Lowest allowed relative margin for triggering a branch split.
pub const MIN_BRANCH_MARGIN: f64 = 0.0;
/// Highest allowed relative margin for triggering a branch split.
pub const MAX_BRANCH_MARGIN: f64 = 0.5;
/// Default relative margin `(p1 - p2) / (p1 + p2)` below which a step branches.
pub const DEFAULT_BRANCH_MARGIN: f64 = 0.20;

/// Behavior the walk honors, separate from the provider settings.
#[derive(Clone, Debug)]
pub struct SortSettings {
    /// How far below the walk root the walk may descend.
    /// The root counts as level zero, so at most `max_depth` descents into child folders happen.
    pub max_depth: usize,
    /// Maximum nested branch splits (`n` in `0..=3`),
    /// exploring at most `2^n` paths (`0` = 1 path / disabled, `1` = 2, `2` = 4, `3` = 8).
    pub branch_depth: usize,
    /// Relative margin `(p1 - p2) / (p1 + p2)` below which a step splits into two branches.
    pub branch_margin: f64,
    /// Optional vault-specific guidance appended to the sorting instructions.
    pub extra_instructions: Option<String>,
}

impl SortSettings {
    /// Build settings, rejecting values outside the shared bounds.
    /// Vault files travel with the vault, so every layer goes through here.
    ///
    /// # Errors
    ///
    /// Returns an error naming the field when a value is outside its bound.
    pub fn new(
        max_depth: usize,
        branch_depth: usize,
        branch_margin: f64,
        extra_instructions: Option<String>,
    ) -> Result<Self> {
        ensure!(
            (MIN_DEPTH..=MAX_DEPTH).contains(&max_depth),
            "max_depth must be between {MIN_DEPTH} and {MAX_DEPTH}, got {max_depth}"
        );
        ensure!(
            (MIN_BRANCH_DEPTH..=MAX_BRANCH_DEPTH).contains(&branch_depth),
            "branch_depth must be between {MIN_BRANCH_DEPTH} and {MAX_BRANCH_DEPTH}, got {branch_depth}"
        );
        ensure!(
            branch_margin.is_finite()
                && (MIN_BRANCH_MARGIN..=MAX_BRANCH_MARGIN).contains(&branch_margin),
            "branch_margin must be between {MIN_BRANCH_MARGIN} and {MAX_BRANCH_MARGIN}, got {branch_margin}"
        );
        let extra_instructions = extra_instructions
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        Ok(Self {
            max_depth,
            branch_depth,
            branch_margin,
            extra_instructions,
        })
    }
}

impl Default for SortSettings {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_MAX_DEPTH,
            branch_depth: DEFAULT_BRANCH_DEPTH,
            branch_margin: DEFAULT_BRANCH_MARGIN,
            extra_instructions: None,
        }
    }
}

/// What one step of the walk decided.
#[derive(Clone, Debug, Serialize)]
pub struct TraceStep {
    /// The folder the step started from, relative to the vault root.
    pub folder: PathBuf,
    /// What the model chose there.
    pub outcome: TraceOutcome,
    /// Probability per option, when the provider returned them.
    pub probabilities: Option<BTreeMap<String, f64>>,
    /// The provider's confidence, when it returned one.
    pub confidence: Option<f64>,
}

/// The outcome recorded in a [`TraceStep`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceOutcome {
    /// The note stays in the step's folder.
    Stay,
    /// Name of the child folder the walk descended into.
    Enter(String),
}

/// Record of a conditional branch split: both expanded branches and the final comparison (if run).
#[derive(Clone, Debug, Serialize)]
pub struct BranchTrace {
    /// Folder where the walk split into two branches, relative to the vault root.
    pub split_at: PathBuf,
    /// The two expanded branch outcomes (each with its own `trace` and optional nested `branch`).
    pub branches: Vec<SortOutcome>,
    /// Final head-to-head model choice between two distinct settled leaves, when run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Choice>,
}

/// A completed walk: where the note belongs, with the evidence.
#[derive(Clone, Debug, Serialize)]
pub struct SortPlan {
    /// The note as it exists on disk, absolute.
    pub note: PathBuf,
    /// Where the note belongs, absolute.
    pub destination: PathBuf,
    /// One entry per visited folder, in walk order.
    pub trace: Vec<TraceStep>,
    /// Conditional branching record when a close split expanded a second branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<Box<BranchTrace>>,
}

/// Why a walk stopped without a destination.
/// Undecided is an answer: the user files the note themselves rather than accept a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UndecidedReason {
    /// The model's best answer scored below the confidence threshold.
    LowConfidence,
    /// The walk ran out of model calls before settling.
    DepthExceeded,
}

/// One ranked candidate destination folder surfaced when a walk ends undecided.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SortCandidate {
    /// Candidate destination folder, relative to the vault root.
    pub folder: PathBuf,
    /// Score or probability assigned to this candidate.
    pub confidence: f64,
}

/// A walk that ended without a destination.
#[derive(Clone, Debug, Serialize)]
pub struct Undecided {
    /// The note that could not be sorted.
    pub note: PathBuf,
    /// Why the walk stopped.
    pub reason: UndecidedReason,
    /// The folder the walk stopped at, relative to the vault root.
    pub stopped_at: PathBuf,
    /// The option the model leaned toward when the walk stopped.
    pub preferred: String,
    /// The score of that option, when the provider returned one.
    pub confidence: Option<f64>,
    /// Ranked candidate destination folders (relative to vault root) for quick-pick UX.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<SortCandidate>,
    /// The steps taken before the stop, in walk order.
    pub trace: Vec<TraceStep>,
    /// Conditional branching record when a close split expanded a second branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<Box<BranchTrace>>,
}

/// The result of a walk: a plan to apply, or an explicit undecided verdict.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SortOutcome {
    /// The note has a destination.
    Plan(SortPlan),
    /// The model could not settle within the guards.
    Undecided(Undecided),
}

/// Everything the walk needs beside the model: vault catalog, walk root, and folder purposes.
pub struct SortRequest<'a> {
    /// Vault catalog providing storage access and vault root.
    pub catalog: &'a VaultCatalog,
    /// Where to sort from. The walk never considers folders above it.
    pub root: &'a Path,
    /// The folder purposes of the vault.
    pub purposes: &'a Purposes,
    /// The note to sort, inside `root`.
    pub note: &'a Path,
}
