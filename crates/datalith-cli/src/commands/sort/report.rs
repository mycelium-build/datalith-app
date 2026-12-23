//! Rendering and JSON serialization for `datalith sort` outcomes (single-note and batch).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;

use datalith_ai::{SortCandidate, SortOutcome, SortPlan, Undecided, UndecidedReason};

/// Outcome of executing a sort on one note, ready to be printed or serialized.
#[derive(Debug)]
pub(super) enum NoteResult {
    /// Walk settled on a destination, `applied_sources` is `Some` when the move was applied.
    Plan {
        plan: SortPlan,
        applied_sources: Option<usize>,
    },
    /// Walk stopped without settling.
    Undecided(Undecided),
    /// Per-note operational failure during a batch run.
    Error { note: PathBuf, error: String },
}

impl NoteResult {
    /// Serialize this single note result in the CLI's `--json` contract.
    fn to_json(&self) -> Result<serde_json::Value> {
        match self {
            Self::Plan {
                plan,
                applied_sources,
            } => {
                let mut value = serde_json::to_value(SortOutcome::Plan(plan.clone()))?;
                if let (Some(object), Some(sources)) = (value.as_object_mut(), *applied_sources) {
                    object.insert("applied".to_string(), serde_json::Value::Bool(true));
                    object.insert(
                        "updated_sources".to_string(),
                        serde_json::Value::from(sources),
                    );
                }
                Ok(value)
            }
            Self::Undecided(undecided) => Ok(serde_json::to_value(SortOutcome::Undecided(
                undecided.clone(),
            ))?),
            Self::Error { note, error } => Ok(serde_json::json!({
                "outcome": "error",
                "note": note,
                "error": error,
            })),
        }
    }
}

/// Whether the reporter is rendering a single note or a batch run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReportMode {
    Single,
    Batch,
}

/// Prints single-note or batch sort results in either human-readable text or JSON.
/// Human output is always one line per note, with a summary footer in batch mode.
pub(super) struct SortReporter<W> {
    out: W,
    canonical_vault_base: PathBuf,
    wants_apply: bool,
    json: bool,
    mode: ReportMode,
    total: usize,
    moved: usize,
    had_undecided: bool,
    json_items: Vec<serde_json::Value>,
}

impl<W: Write> SortReporter<W> {
    pub(super) fn new(
        out: W,
        vault_base: &Path,
        wants_apply: bool,
        json: bool,
        mode: ReportMode,
    ) -> Self {
        let canonical_vault_base = vault_base
            .canonicalize()
            .unwrap_or_else(|_| vault_base.to_path_buf());
        Self {
            out,
            canonical_vault_base,
            wants_apply,
            json,
            mode,
            total: 0,
            moved: 0,
            had_undecided: false,
            json_items: Vec::new(),
        }
    }

    /// Record one note result, streaming its line immediately in human mode
    /// or buffering it for JSON emission on [`Self::finish`].
    pub(super) fn record(&mut self, result: &NoteResult) -> Result<()> {
        self.total = self.total.saturating_add(1);
        match result {
            NoteResult::Plan {
                plan,
                applied_sources: Some(_),
            } if plan.destination != plan.note => {
                self.moved = self.moved.saturating_add(1);
            }
            NoteResult::Undecided(_) => {
                self.had_undecided = true;
            }
            NoteResult::Plan { .. } | NoteResult::Error { .. } => {}
        }

        if self.json {
            self.json_items.push(result.to_json()?);
        } else {
            self.write_row(result)?;
        }
        Ok(())
    }

    /// Emit the batch summary footer (or JSON output) and return the process exit code (`0` or `2`).
    pub(super) fn finish(&mut self) -> Result<ExitCode> {
        if self.json {
            match self.mode {
                ReportMode::Single => {
                    if let Some(item) = self.json_items.first() {
                        writeln!(self.out, "{item}")?;
                    }
                }
                ReportMode::Batch => {
                    let envelope = serde_json::json!({
                        "outcome": "batch",
                        "items": self.json_items,
                    });
                    writeln!(self.out, "{envelope}")?;
                }
            }
        } else if self.mode == ReportMode::Batch {
            if self.total == 0 {
                writeln!(self.out, "no searchable notes to sort")?;
            } else if self.wants_apply {
                writeln!(self.out, "applied: {} note(s) moved", self.moved)?;
            } else {
                writeln!(self.out, "(dry run - re-run with --apply to move)")?;
            }
        }

        if self.had_undecided {
            Ok(ExitCode::from(2))
        } else {
            Ok(ExitCode::SUCCESS)
        }
    }

    fn write_row(&mut self, result: &NoteResult) -> Result<()> {
        match result {
            NoteResult::Plan {
                plan,
                applied_sources,
            } => {
                let src = self.relative_display(&plan.note);
                if plan.destination == plan.note {
                    writeln!(self.out, "{src} -> (already in place)")?;
                } else {
                    let dest = self.relative_display(&plan.destination);
                    match applied_sources {
                        Some(sources) => {
                            writeln!(
                                self.out,
                                "{src} -> {dest} (moved, {sources} backlink source(s))"
                            )?;
                        }
                        None => writeln!(self.out, "{src} -> {dest}")?,
                    }
                }
            }
            NoteResult::Undecided(undecided) => {
                let src = self.relative_display(&undecided.note);
                let reason = format_reason(undecided);
                if undecided.candidates.is_empty() {
                    writeln!(self.out, "{src} -> undecided ({reason})")?;
                } else {
                    writeln!(
                        self.out,
                        "{src} -> undecided ({reason}, candidates: {})",
                        format_candidates(&undecided.candidates)
                    )?;
                }
            }
            NoteResult::Error { note, error } => {
                let src = self.relative_display(note);
                writeln!(self.out, "{src} -> error: {error}")?;
            }
        }
        Ok(())
    }

    fn relative_display(&self, path: &Path) -> String {
        path.strip_prefix(&self.canonical_vault_base).map_or_else(
            |_| path.display().to_string(),
            |rel| rel.display().to_string(),
        )
    }
}

fn format_score(score: Option<f64>) -> String {
    score.map_or_else(|| "none".to_string(), |value| format!("{value:.2}"))
}

fn format_reason(undecided: &Undecided) -> String {
    let score = format_score(undecided.confidence);
    match undecided.reason {
        UndecidedReason::LowConfidence => {
            format!("low confidence: {} at {score}", undecided.preferred)
        }
        UndecidedReason::DepthExceeded => {
            format!(
                "depth cap reached: {} (confidence {score})",
                undecided.preferred
            )
        }
    }
}

const MAX_DISPLAY_CANDIDATES: usize = 3;

fn format_candidates(candidates: &[SortCandidate]) -> String {
    candidates
        .iter()
        .take(MAX_DISPLAY_CANDIDATES)
        .map(|candidate| {
            format!(
                "{} ({:.2})",
                candidate.folder.display(),
                candidate.confidence
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
