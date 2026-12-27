//! Domain state for an active batch sort review session.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{Entity, FocusHandle};

use datalith_ai::{SortCandidate, SortOutcome, UndecidedReason};

use crate::ui::notifications::LiveNotificationMessage;

/// Per-note status inside an active batch sort session.
#[derive(Clone, Debug)]
pub enum BatchRowStatus {
    Pending,
    Sorting,
    Planned {
        destination: PathBuf,
        relative_folder: String,
        confidence: Option<f64>,
    },
    Applied {
        relative_folder: String,
    },
    AlreadyInPlace,
    Undecided {
        reason: UndecidedReason,
        candidates: Vec<SortCandidate>,
        picked_folder: Option<PathBuf>,
    },
    Failed(String),
}

/// One row of the batch sort review table.
#[derive(Clone, Debug)]
pub struct BatchSortRow {
    /// Absolute path of the note on disk.
    pub note: PathBuf,
    /// Display path relative to the vault root.
    pub relative_note: String,
    /// Current outcome of sorting this note.
    pub status: BatchRowStatus,
    /// When `true`, the user clicked Undo/Skip on this row so Apply leaves it untouched.
    pub excluded: bool,
}

impl BatchSortRow {
    /// Effective destination path if this row should be moved on Apply.
    #[must_use]
    pub fn active_destination(&self, vault_root: &Path) -> Option<PathBuf> {
        if self.excluded {
            return None;
        }
        match &self.status {
            BatchRowStatus::Planned { destination, .. } if destination != &self.note => {
                Some(destination.clone())
            }
            BatchRowStatus::Undecided {
                picked_folder: Some(folder),
                ..
            } => {
                let file_name = self.note.file_name()?;
                let dir = if folder == Path::new(".") {
                    vault_root.to_path_buf()
                } else {
                    vault_root.join(folder)
                };
                let dest = dir.join(file_name);
                (dest != self.note).then_some(dest)
            }
            _ => None,
        }
    }

    /// Whether the row currently has a planned or picked move that can be undone/skipped.
    #[must_use]
    pub fn has_move_action(&self) -> bool {
        match &self.status {
            BatchRowStatus::Planned { destination, .. } => destination != &self.note,
            BatchRowStatus::Undecided {
                picked_folder: Some(_),
                ..
            } => true,
            _ => false,
        }
    }
}

/// State for an in-progress or completed batch sort awaiting review & apply.
pub struct BatchSortState {
    /// Stable ID matching the persistent notification.
    pub id: u64,
    /// Dialog header title.
    pub title: String,
    /// Vault root anchoring relative paths and candidate folders.
    pub vault_root: PathBuf,
    /// Whether the review popup is currently visible.
    pub open: bool,
    /// Whether background sorting is still running.
    pub in_progress: bool,
    /// Whether staged moves are currently being applied on a background thread.
    pub applying: bool,
    /// Ordered list of notes in this batch.
    pub rows: Vec<BatchSortRow>,
    /// Focus handle for the modal dialog.
    pub focus_handle: FocusHandle,
    /// Reactive message entity for the in-progress notification toast.
    pub toast: Option<Entity<LiveNotificationMessage>>,
}

impl BatchSortState {
    #[must_use]
    pub fn new(
        id: u64,
        title: String,
        vault_root: PathBuf,
        notes: &[PathBuf],
        focus_handle: FocusHandle,
    ) -> Self {
        let rows = notes
            .iter()
            .map(|note| BatchSortRow {
                note: note.clone(),
                relative_note: relative_display(note, &vault_root),
                status: BatchRowStatus::Pending,
                excluded: false,
            })
            .collect();
        Self {
            id,
            title,
            vault_root,
            open: false,
            in_progress: true,
            applying: false,
            rows,
            focus_handle,
            toast: None,
        }
    }

    /// Number of notes that have finished sorting (success, undecided, or error).
    #[must_use]
    pub fn completed_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.status,
                    BatchRowStatus::Pending | BatchRowStatus::Sorting
                )
            })
            .count()
    }

    /// Number of notes currently scheduled to move when Apply is clicked.
    #[must_use]
    pub fn active_move_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.active_destination(&self.vault_root).is_some())
            .count()
    }

    /// Number of notes currently undecided without a user-selected candidate.
    #[must_use]
    pub fn undecided_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| {
                !row.excluded
                    && matches!(
                        row.status,
                        BatchRowStatus::Undecided {
                            picked_folder: None,
                            ..
                        }
                    )
            })
            .count()
    }

    /// Update one row from a finished `sort_walk` result.
    pub fn record_result(&mut self, index: usize, result: anyhow::Result<SortOutcome>) {
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        row.status = match result {
            Ok(SortOutcome::Plan(plan)) => {
                if plan.destination == plan.note {
                    BatchRowStatus::AlreadyInPlace
                } else {
                    let relative_folder = plan.destination.parent().map_or_else(
                        || ".".to_string(),
                        |p| relative_display(p, &self.vault_root),
                    );
                    let confidence = plan
                        .branch
                        .as_ref()
                        .and_then(|branch| branch.comparison.as_ref())
                        .and_then(|comparison| comparison.confidence)
                        .or_else(|| plan.trace.last().and_then(|step| step.confidence));
                    BatchRowStatus::Planned {
                        destination: plan.destination,
                        relative_folder,
                        confidence,
                    }
                }
            }
            Ok(SortOutcome::Undecided(undecided)) => BatchRowStatus::Undecided {
                reason: undecided.reason,
                candidates: undecided.candidates,
                picked_folder: None,
            },
            Err(error) => BatchRowStatus::Failed(error.to_string()),
        };
    }

    /// Mark rows `Applied` or `Failed` after an apply pass finishes.
    pub(super) fn record_apply_outcome(
        &mut self,
        moved_pairs: &[(PathBuf, PathBuf)],
        failures: &[(PathBuf, String)],
    ) {
        let moved_map: HashMap<&Path, &Path> = moved_pairs
            .iter()
            .map(|(src, dst)| (src.as_path(), dst.as_path()))
            .collect();
        let failure_map: HashMap<&Path, &str> = failures
            .iter()
            .map(|(src, reason)| (src.as_path(), reason.as_str()))
            .collect();
        self.applying = false;
        for row in &mut self.rows {
            if let Some(destination) = moved_map.get(row.note.as_path()) {
                let relative_folder = destination.parent().map_or_else(
                    || ".".to_string(),
                    |parent| relative_display(parent, &self.vault_root),
                );
                row.status = BatchRowStatus::Applied { relative_folder };
            } else if let Some(reason) = failure_map.get(row.note.as_path()) {
                row.status = BatchRowStatus::Failed((*reason).to_string());
            }
        }
    }

    /// Number of rows currently in the failed state.
    #[must_use]
    pub fn failed_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| matches!(row.status, BatchRowStatus::Failed(_)))
            .count()
    }

    /// Summary line for the persistent notification.
    #[must_use]
    pub fn notification_title(&self) -> String {
        let total = self.rows.len();
        if self.in_progress {
            let done = self.completed_count();
            return format!("{}: sorting {done}/{total}…", self.title);
        }
        if self.applying {
            return format!("{}: applying moves…", self.title);
        }
        let moves = self.active_move_count();
        let undecided = self.undecided_count();
        let failed = self.failed_count();
        if undecided > 0 {
            format!(
                "{}: {moves} to move, {undecided} undecided, ready to review",
                self.title
            )
        } else if moves > 0 {
            format!("{}: {moves} note(s) ready to apply", self.title)
        } else if failed > 0 {
            format!("{}: {failed} failed — review errors", self.title)
        } else {
            format!("{}: finished (no moves pending)", self.title)
        }
    }
}

pub(super) fn relative_display(path: &Path, vault_root: &Path) -> String {
    let canonical_root = vault_root
        .canonicalize()
        .unwrap_or_else(|_| vault_root.to_path_buf());
    match path.strip_prefix(&canonical_root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}
