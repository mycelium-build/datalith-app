//! Batch sort review popup:
//! displays live/completed sort results in a 3-column table (File, Result, Undo/Restore)
//! with quick-pick candidate buttons for undecided notes and a bottom Apply bar.
//! Closing the popup keeps the staged results
//! and the permanent notification so the user can reopen and apply at any time.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px, rems,
};

use datalith_ai::{SortCandidate, SortOutcome, UndecidedReason};
use datalith_ui::modal::Dialog;
use datalith_vault::{CatalogState, VaultCatalog, file_ops};

use crate::app::AppState;
use crate::ui::{DatalithView, notifications};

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

/// Pending confirmation before starting a batch sort (shows note count and cap).
pub struct BatchSortConfirm {
    /// Batch title passed to [`BatchSortState`] once confirmed.
    pub title: String,
    /// Human-readable scope label shown in the confirmation prompt (e.g. `"Projects"`).
    pub scope_label: String,
    /// Total sortable notes discovered before applying the batch cap.
    pub total_found: usize,
    /// Capped list of notes that will be queued if confirmed.
    pub notes: Vec<PathBuf>,
    /// Ready vault catalog to run the batch against.
    pub catalog: VaultCatalog,
    /// Focus handle for the confirmation dialog.
    pub focus_handle: FocusHandle,
    /// Requests initial dialog focus on the next render pass.
    pub needs_focus: bool,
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
    fn record_apply_outcome(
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

impl DatalithView {
    /// Focus the batch sort confirmation dialog when it first opens.
    pub(crate) fn ensure_batch_sort_confirm(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(confirm) = self.pending_batch_confirm.as_mut()
            && confirm.needs_focus
        {
            confirm.needs_focus = false;
            confirm.focus_handle.focus(window, cx);
        }
    }

    /// Close the pending batch sort confirmation without starting any model calls.
    pub(crate) fn cancel_batch_sort_confirm(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_batch_confirm = None;
        cx.notify();
    }

    /// Confirm the pending batch sort and begin running the walks.
    pub(crate) fn confirm_batch_sort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.pending_batch_confirm.take() else {
            return;
        };
        crate::app::ai::start_batch_sort_in_view(
            self,
            confirm.title,
            confirm.notes,
            confirm.catalog,
            cx,
        );
    }

    /// Render the confirmation dialog before a folder or large batch sort starts.
    pub(crate) fn render_batch_sort_confirm_overlay(&self, cx: &Context<Self>) -> AnyElement {
        let Some(confirm) = self.pending_batch_confirm.as_ref() else {
            return div().into_any_element();
        };
        let queued = confirm.notes.len();
        let capped = confirm.total_found > queued;
        let title = if capped {
            format!(
                "Sort {queued} of {} notes in {}?",
                confirm.total_found, confirm.scope_label
            )
        } else {
            format!(
                "Sort {} in {}?",
                note_count_label(queued),
                confirm.scope_label
            )
        };
        let body = if capped {
            format!(
                "Found {} notes. Batches are capped at {queued} notes to limit model calls, only the first {queued} will be sorted. You can review every proposed move before applying.",
                confirm.total_found
            )
        } else {
            "This runs AI sorting on each note in the selection. You can review every proposed move before applying."
                .to_string()
        };
        let confirm_label = format!("Sort {}", note_count_label(queued));

        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap_2()
            .pt_1()
            .child(
                Button::new("batch-sort-confirm-cancel")
                    .ghost()
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.cancel_batch_sort_confirm(window, cx);
                    })),
            )
            .child(
                Button::new("batch-sort-confirm-start")
                    .primary()
                    .small()
                    .label(confirm_label)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.confirm_batch_sort(window, cx);
                    })),
            );

        Dialog::new(
            "batch-sort-confirm",
            &confirm.focus_handle,
            |view: &mut Self, window, cx| view.cancel_batch_sort_confirm(window, cx),
        )
        .title(title)
        .w(rems(32.))
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(body),
        )
        .child(footer)
        .render(cx)
    }

    /// Open (or reopen) the batch sort review popup and focus it.
    pub(crate) fn open_batch_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(batch) = self.batch_sort.as_mut() {
            batch.open = true;
            batch.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    /// Close the batch sort popup while keeping the staged results and permanent notification.
    pub(crate) fn close_batch_sort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(batch) = self.batch_sort.as_mut() {
            batch.open = false;
            cx.notify();
        }
    }

    /// Discard the staged batch sort and dismiss its permanent notification.
    pub(crate) fn discard_batch_sort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.batch_sort.as_ref().is_some_and(|batch| batch.applying) {
            return;
        }
        if let Some(batch) = self.batch_sort.take() {
            notifications::remove_batch_sort_notification(batch.id, cx);
            cx.notify();
        }
    }

    /// Toggle a row's excluded/undo state (or clear a quick-pick candidate on an undecided row).
    pub(crate) fn toggle_batch_row_undo(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(batch) = self.batch_sort.as_mut() else {
            return;
        };
        if batch.applying {
            return;
        }
        let Some(row) = batch.rows.get_mut(index) else {
            return;
        };
        if let BatchRowStatus::Undecided {
            picked_folder: picked @ Some(_),
            ..
        } = &mut row.status
        {
            *picked = None;
            row.excluded = false;
        } else {
            row.excluded = !row.excluded;
        }
        cx.notify();
    }

    /// Pick one of the suggested candidate folders for an undecided row.
    pub(crate) fn pick_batch_row_candidate(
        &mut self,
        index: usize,
        folder: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(batch) = self.batch_sort.as_mut() else {
            return;
        };
        if batch.applying {
            return;
        }
        if let Some(row) = batch.rows.get_mut(index)
            && let BatchRowStatus::Undecided { picked_folder, .. } = &mut row.status
        {
            *picked_folder = Some(folder);
            row.excluded = false;
        }
        cx.notify();
    }

    /// Apply every active planned/picked move in the batch through the vault catalog.
    /// Moves and per-move catalog refreshes run sequentially on a background thread
    /// so backlinks stay consistent without blocking the UI.
    pub(crate) fn apply_batch_sort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(catalog) = self
            .vault_catalog
            .as_ref()
            .filter(|catalog| catalog.state() == CatalogState::Ready)
            .cloned()
        else {
            self.pending_notifications
                .push(notifications::sort_while_loading());
            cx.notify();
            return;
        };
        let Some(batch) = self.batch_sort.as_mut() else {
            return;
        };
        if batch.in_progress || batch.applying {
            return;
        }
        let batch_id = batch.id;
        let vault_root = batch.vault_root.clone();
        let planned_moves: Vec<(PathBuf, PathBuf)> = batch
            .rows
            .iter()
            .filter_map(|row| {
                row.active_destination(&batch.vault_root)
                    .map(|destination| (row.note.clone(), destination))
            })
            .collect();
        if planned_moves.is_empty() {
            return;
        }
        batch.applying = true;
        let applying_title = batch.notification_title();
        notifications::replace_batch_sort_notification(
            batch_id,
            applying_title,
            "Review",
            false,
            open_batch_popup,
            cx,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { run_batch_moves(&catalog, &planned_moves) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let moved_pairs = outcome.moved;
                let failures = outcome.failures;
                view.apply_batch_renames_to_ui(&moved_pairs, cx);

                let moved_count = moved_pairs.len();
                let failed_count = failures.len();
                let first_error = failures.first().map(|(src, reason)| {
                    format!("{}: {reason}", relative_display(src, &vault_root))
                });

                if let Some(batch) = view.batch_sort.as_mut()
                    && batch.id == batch_id
                {
                    batch.record_apply_outcome(&moved_pairs, &failures);
                    if failed_count == 0 {
                        view.batch_sort = None;
                        notifications::remove_batch_sort_notification(batch_id, cx);
                    } else {
                        let updated_title = batch.notification_title();
                        notifications::replace_batch_sort_notification(
                            batch_id,
                            updated_title,
                            "Review",
                            true,
                            open_batch_popup,
                            cx,
                        );
                    }
                }

                view.pending_notifications
                    .push(notifications::batch_sort_applied(
                        moved_count,
                        failed_count,
                        first_error.as_deref(),
                        move |_, cx| undo_batch_moves(&moved_pairs, cx),
                    ));
                cx.notify();
            });
        })
        .detach();
    }

    /// Render the batch sort review popup when open.
    pub(crate) fn render_batch_sort_overlay(&self, cx: &Context<Self>) -> AnyElement {
        let Some(batch) = self.batch_sort.as_ref().filter(|batch| batch.open) else {
            return div().into_any_element();
        };

        let total = batch.rows.len();
        let done = batch.completed_count();
        let active_moves = batch.active_move_count();

        let mut table_body = v_flex().w_full();
        for (index, row) in batch.rows.iter().enumerate() {
            table_body = table_body.child(render_batch_row(index, row, batch.applying, cx));
        }

        let table = v_flex()
            .w_full()
            .border(px(1.))
            .border_color(cx.theme().border)
            .rounded_md()
            .overflow_hidden()
            .child(render_table_header(cx))
            .child(
                div()
                    .id("batch-sort-table-body")
                    .w_full()
                    .max_h(rems(24.))
                    .overflow_y_scrollbar()
                    .child(table_body),
            );

        let footer = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .pt_1()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(if batch.in_progress {
                        format!("Sorting {done}/{total}…")
                    } else if batch.applying {
                        "Applying moves…".to_string()
                    } else {
                        format!("{active_moves} move(s) ready")
                    }),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("batch-sort-discard")
                            .ghost()
                            .small()
                            .label("Discard")
                            .disabled(batch.applying)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.discard_batch_sort(window, cx);
                            })),
                    )
                    .child(
                        Button::new("batch-sort-close")
                            .outline()
                            .small()
                            .label("Close")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.close_batch_sort(window, cx);
                            })),
                    )
                    .child(
                        Button::new("batch-sort-apply")
                            .primary()
                            .small()
                            .label(format!("Apply ({active_moves})"))
                            .disabled(batch.in_progress || batch.applying || active_moves == 0)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.apply_batch_sort(window, cx);
                            })),
                    ),
            );

        Dialog::new(
            "batch-sort-review",
            &batch.focus_handle,
            |view: &mut Self, window, cx| view.close_batch_sort(window, cx),
        )
        .title(batch.title.clone())
        .w(rems(54.))
        .child(table)
        .child(footer)
        .render(cx)
    }
}

fn render_table_header(cx: &Context<DatalithView>) -> AnyElement {
    h_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_3()
        .bg(cx.theme().muted)
        .border_b(px(1.))
        .border_color(cx.theme().border)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(div().flex_1().min_w_0().child("File"))
        .child(div().flex_1().min_w_0().child("Result"))
        .child(div().w(rems(6.)).flex_none().text_right().child("Action"))
        .into_any_element()
}

fn render_batch_row(
    index: usize,
    row: &BatchSortRow,
    applying: bool,
    cx: &Context<DatalithView>,
) -> AnyElement {
    let result_cell = render_result_cell(index, row, applying, cx);
    let action_cell = render_action_cell(index, row, applying, cx);
    h_flex()
        .id(SharedString::from(format!(
            "batch-sort-row-{}",
            row.relative_note
        )))
        .w_full()
        .px_3()
        .py_2()
        .gap_3()
        .items_center()
        .border_b(px(1.))
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(if row.excluded {
                    cx.theme().muted_foreground
                } else {
                    cx.theme().foreground
                })
                .child(row.relative_note.clone()),
        )
        .child(div().flex_1().min_w_0().child(result_cell))
        .child(
            h_flex()
                .w(rems(6.))
                .flex_none()
                .justify_end()
                .child(action_cell),
        )
        .into_any_element()
}

fn render_result_cell(
    index: usize,
    row: &BatchSortRow,
    applying: bool,
    cx: &Context<DatalithView>,
) -> AnyElement {
    if row.excluded {
        return div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Skipped (undone)")
            .into_any_element();
    }
    match &row.status {
        BatchRowStatus::Pending => div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Queued")
            .into_any_element(),
        BatchRowStatus::Sorting => div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Sorting…")
            .into_any_element(),
        BatchRowStatus::Planned {
            relative_folder,
            confidence,
            ..
        } => {
            let text = confidence.map_or_else(
                || relative_folder.clone(),
                |score| format!("{relative_folder} ({:.0}%)", score * 100.0),
            );
            div().text_sm().child(text).into_any_element()
        }
        BatchRowStatus::Applied { relative_folder } => div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(format!("Moved to {relative_folder}"))
            .into_any_element(),
        BatchRowStatus::AlreadyInPlace => div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Already in place")
            .into_any_element(),
        BatchRowStatus::Undecided {
            reason,
            candidates,
            picked_folder,
        } => {
            if let Some(folder) = picked_folder {
                return div()
                    .text_sm()
                    .child(format!("{} (selected)", folder.display()))
                    .into_any_element();
            }
            let reason_label = match reason {
                UndecidedReason::LowConfidence => "Undecided (low confidence)",
                UndecidedReason::DepthExceeded => "Undecided (max depth)",
            };
            let mut col = v_flex().gap_1().child(
                div()
                    .text_sm()
                    .text_color(cx.theme().warning_foreground)
                    .child(reason_label),
            );
            if !candidates.is_empty() {
                let mut picks = h_flex().gap_1().flex_wrap();
                for (cand_ix, cand) in candidates.iter().take(3).enumerate() {
                    let folder = cand.folder.clone();
                    let label = format!(
                        "{} ({:.0}%)",
                        cand.folder.display(),
                        cand.confidence * 100.0
                    );
                    picks = picks.child(
                        Button::new(SharedString::from(format!("batch-pick-{index}-{cand_ix}")))
                            .outline()
                            .xsmall()
                            .label(label)
                            .disabled(applying)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.pick_batch_row_candidate(index, folder.clone(), cx);
                            })),
                    );
                }
                col = col.child(picks);
            }
            col.into_any_element()
        }
        BatchRowStatus::Failed(message) => div()
            .text_sm()
            .text_color(cx.theme().danger_foreground)
            .child(format!("Error: {message}"))
            .into_any_element(),
    }
}

fn render_action_cell(
    index: usize,
    row: &BatchSortRow,
    applying: bool,
    cx: &Context<DatalithView>,
) -> AnyElement {
    if !row.has_move_action() {
        return div().into_any_element();
    }
    if row.excluded {
        return Button::new(SharedString::from(format!("batch-restore-{index}")))
            .ghost()
            .xsmall()
            .label("Restore")
            .disabled(applying)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.toggle_batch_row_undo(index, cx);
            }))
            .into_any_element();
    }
    Button::new(SharedString::from(format!("batch-undo-{index}")))
        .ghost()
        .xsmall()
        .icon(IconName::Undo)
        .label("Undo")
        .disabled(applying)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.toggle_batch_row_undo(index, cx);
        }))
        .into_any_element()
}

struct BatchMoveOutcome {
    moved: Vec<(PathBuf, PathBuf)>,
    failures: Vec<(PathBuf, String)>,
}

/// Run a sequence of file moves through the vault catalog on a background thread,
/// refreshing affected paths after each move so later moves see updated backlinks.
/// Refuses to overwrite an existing file at a destination or move two notes to the same path.
fn run_batch_moves(catalog: &VaultCatalog, moves: &[(PathBuf, PathBuf)]) -> BatchMoveOutcome {
    let mut succeeded = Vec::new();
    let mut failures = Vec::new();
    let mut seen_destinations: HashSet<PathBuf> = HashSet::new();
    for (source, destination) in moves {
        if source == destination {
            failures.push((source.clone(), "already at destination".to_string()));
            continue;
        }
        if datalith_vault::source::is_read_only(source)
            || datalith_vault::source::is_read_only(destination)
        {
            failures.push((source.clone(), "target vault is read-only".to_string()));
            continue;
        }
        if datalith_vault::source::exists(destination) {
            failures.push((source.clone(), "a note already exists there".to_string()));
            continue;
        }
        if !seen_destinations.insert(destination.clone()) {
            failures.push((
                source.clone(),
                "another note in this batch targets the same path".to_string(),
            ));
            continue;
        }
        match file_ops::rename(catalog, source, destination) {
            Ok(result) => {
                catalog.refresh_paths(result.affected_paths(source, destination));
                succeeded.push((source.clone(), destination.clone()));
            }
            Err(error) => {
                failures.push((source.clone(), error.to_string()));
            }
        }
    }
    BatchMoveOutcome {
        moved: succeeded,
        failures,
    }
}

fn undo_batch_moves(moved_pairs: &[(PathBuf, PathBuf)], cx: &gpui_kit::App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    let Some(catalog) = view
        .read(cx)
        .vault_catalog
        .as_ref()
        .filter(|catalog| catalog.state() == CatalogState::Ready)
        .cloned()
    else {
        return;
    };
    let vault_root = catalog.root();
    let reverse_moves: Vec<(PathBuf, PathBuf)> = moved_pairs
        .iter()
        .rev()
        .map(|(original, destination)| (destination.clone(), original.clone()))
        .collect();
    cx.spawn(async move |cx| {
        let outcome = cx
            .background_executor()
            .spawn(async move { run_batch_moves(&catalog, &reverse_moves) })
            .await;
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.apply_batch_renames_to_ui(&outcome.moved, cx);
                let restored = outcome.moved.len();
                let failed = outcome.failures.len();
                let first_error = outcome.failures.first().map(|(src, reason)| {
                    format!("{}: {reason}", relative_display(src, &vault_root))
                });
                view.pending_notifications
                    .push(notifications::batch_sort_undone(
                        restored,
                        failed,
                        first_error.as_deref(),
                    ));
                cx.notify();
            });
        });
    })
    .detach();
}

fn open_batch_popup(window: &mut Window, cx: &mut gpui_kit::App) {
    if let Some(view) = AppState::view(cx) {
        view.update(cx, |view, cx| {
            view.open_batch_sort(window, cx);
        });
    }
}

fn note_count_label(count: usize) -> String {
    if count == 1 {
        "1 note".to_string()
    } else {
        format!("{count} notes")
    }
}

fn relative_display(path: &Path, vault_root: &Path) -> String {
    let canonical_root = vault_root
        .canonicalize()
        .unwrap_or_else(|_| vault_root.to_path_buf());
    match path.strip_prefix(&canonical_root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};
    use std::fs;

    fn test_catalog(root: &Path) -> VaultCatalog {
        let file_types = RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )]);
        let catalog = VaultCatalog::open(root, file_types).unwrap();
        let start = std::time::Instant::now();
        while catalog.state() == CatalogState::Syncing {
            assert!(
                start.elapsed() <= std::time::Duration::from_secs(5),
                "VaultCatalog sync did not complete within 5s"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        catalog
    }

    #[test]
    fn batch_moves_refuse_to_overwrite_existing_or_colliding_destinations() {
        let root = std::env::temp_dir().join(format!(
            "datalith-batch-moves-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(root.join("Projects")).unwrap();
        fs::create_dir_all(root.join("Archive")).unwrap();
        fs::create_dir_all(root.join("Work")).unwrap();

        let first = root.join("Projects/notes.md");
        let second = root.join("Archive/notes.md");
        let existing_src = root.join("Projects/taken.md");
        let existing_dst = root.join("Work/taken.md");
        fs::write(&first, "from projects").unwrap();
        fs::write(&second, "from archive").unwrap();
        fs::write(&existing_src, "incoming").unwrap();
        fs::write(&existing_dst, "keep existing").unwrap();

        let catalog = test_catalog(&root);
        let work_notes = root.join("Work/notes.md");
        let outcome = run_batch_moves(
            &catalog,
            &[
                (first.clone(), work_notes.clone()),
                (second.clone(), work_notes.clone()),
                (existing_src.clone(), existing_dst.clone()),
            ],
        );

        assert_eq!(outcome.moved, vec![(first, work_notes.clone())]);
        assert_eq!(outcome.failures.len(), 2);
        assert_eq!(fs::read_to_string(&work_notes).unwrap(), "from projects");
        assert_eq!(fs::read_to_string(&second).unwrap(), "from archive");
        assert_eq!(fs::read_to_string(&existing_dst).unwrap(), "keep existing");
        assert_eq!(fs::read_to_string(&existing_src).unwrap(), "incoming");

        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }
}
