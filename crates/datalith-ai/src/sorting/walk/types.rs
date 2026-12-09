//! Public types, bounds, and defaults for the folder walk.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};
use serde::Serialize;

use crate::common::decision::Choice;
use crate::sorting::purposes::Purposes;

/// The shallowest walk cap.
pub const MIN_DEPTH: usize = 1;
/// The deepest walk cap: at most this many descents, so at most this many model calls per note.
pub const MAX_DEPTH: usize = 20;
/// The walk cap used when no file names one.
pub const DEFAULT_MAX_DEPTH: usize = 6;

/// Behavior the walk honors, separate from the provider settings.
#[derive(Clone, Debug)]
pub struct SortSettings {
    /// How far below the walk root the walk may descend.
    /// The root counts as level zero, so at most `max_depth` descents into child folders happen.
    pub max_depth: usize,
}

impl SortSettings {
    /// Build settings, rejecting values outside the shared bounds.
    /// Vault files travel with the vault, so every layer goes through here.
    ///
    /// # Errors
    ///
    /// Returns an error naming the field when a value is outside its bound.
    pub fn new(max_depth: usize) -> Result<Self> {
        ensure!(
            (MIN_DEPTH..=MAX_DEPTH).contains(&max_depth),
            "max_depth must be between {MIN_DEPTH} and {MAX_DEPTH}, got {max_depth}"
        );
        Ok(Self { max_depth })
    }
}

impl Default for SortSettings {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_MAX_DEPTH,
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

/// Record of a conditional beam split: both expanded branches and the final comparison (if run).
#[derive(Clone, Debug, Serialize)]
pub struct BeamTrace {
    /// Folder where the walk split into two branches, relative to the vault root.
    pub split_at: PathBuf,
    /// The two expanded branch outcomes (each with its own `trace`).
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
    /// Conditional beam-search record when a close split expanded a second branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam: Option<Box<BeamTrace>>,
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
    /// Conditional beam-search record when a close split expanded a second branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam: Option<Box<BeamTrace>>,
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

/// Everything the walk needs beside the model: paths and folder purposes.
#[derive(Clone, Debug)]
pub struct SortRequest<'a> {
    /// Where to sort from. The walk never considers folders above it.
    pub root: &'a Path,
    /// The vault root; at or above `root`. Relative paths in the state text
    /// and the folder purposes are anchored here.
    pub vault_root: &'a Path,
    /// The folder purposes of the vault.
    pub purposes: &'a Purposes,
    /// The note to sort, inside `root`.
    pub note: &'a Path,
}
