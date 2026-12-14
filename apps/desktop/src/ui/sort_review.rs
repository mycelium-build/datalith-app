//! Batch sort review popup:
//! displays live/completed sort results in a 3-column table (File, Result, Undo/Restore)
//! with quick-pick candidate buttons for undecided notes and a bottom Apply bar.
//! Closing the popup keeps the staged results
//! and the permanent notification so the user can reopen and apply at any time.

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

    /// Summary line for the persistent notification.
    #[must_use]
    pub fn notification_title(&self) -> String {
        let total = self.rows.len();
        if self.in_progress {
            let done = self.completed_count();
            return format!("{}: sorting {done}/{total}…", self.title);
        }
        let moves = self.active_move_count();
        let undecided = self.undecided_count();
        if undecided > 0 {
            format!(
                "{}: {moves} to move, {undecided} undecided — ready to review",
                self.title
            )
        } else if moves > 0 {
            format!("{}: {moves} note(s) ready to apply", self.title)
        } else {
            format!("{}: finished (no moves pending)", self.title)
        }
    }
}

impl DatalithView {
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
        let Some(batch) = self.batch_sort.take() else {
            return;
        };
        notifications::remove_batch_sort_notification(batch.id, cx);

        let planned_moves: Vec<(PathBuf, PathBuf)> = batch
            .rows
            .iter()
            .filter_map(|row| {
                row.active_destination(&batch.vault_root)
                    .map(|destination| (row.note.clone(), destination))
            })
            .collect();

        cx.spawn(async move |this, cx| {
            let (moved_pairs, failed_count) = cx
                .background_executor()
                .spawn(async move { run_batch_moves(&catalog, &planned_moves) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.apply_batch_renames_to_ui(&moved_pairs, cx);
                let moved_count = moved_pairs.len();
                view.pending_notifications
                    .push(notifications::batch_sort_applied(
                        moved_count,
                        failed_count,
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
            table_body = table_body.child(render_batch_row(index, row, cx));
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
                            .disabled(batch.in_progress || active_moves == 0)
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

fn render_batch_row(index: usize, row: &BatchSortRow, cx: &Context<DatalithView>) -> AnyElement {
    let result_cell = render_result_cell(index, row, cx);
    let action_cell = render_action_cell(index, row, cx);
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

fn render_result_cell(index: usize, row: &BatchSortRow, cx: &Context<DatalithView>) -> AnyElement {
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

fn render_action_cell(index: usize, row: &BatchSortRow, cx: &Context<DatalithView>) -> AnyElement {
    if !row.has_move_action() {
        return div().into_any_element();
    }
    if row.excluded {
        return Button::new(SharedString::from(format!("batch-restore-{index}")))
            .ghost()
            .xsmall()
            .label("Restore")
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
        .on_click(cx.listener(move |view, _, _, cx| {
            view.toggle_batch_row_undo(index, cx);
        }))
        .into_any_element()
}

/// Run a sequence of file moves through the vault catalog on a background thread,
/// refreshing affected paths after each move so later moves see updated backlinks.
fn run_batch_moves(
    catalog: &VaultCatalog,
    moves: &[(PathBuf, PathBuf)],
) -> (Vec<(PathBuf, PathBuf)>, usize) {
    let mut moved_pairs = Vec::new();
    let mut failed_count = 0usize;
    for (source, destination) in moves {
        if source == destination
            || datalith_vault::source::is_read_only(source)
            || datalith_vault::source::is_read_only(destination)
        {
            failed_count = failed_count.saturating_add(1);
            continue;
        }
        match file_ops::rename(catalog, source, destination) {
            Ok(result) => {
                catalog.refresh_paths(result.affected_paths(source, destination));
                moved_pairs.push((source.clone(), destination.clone()));
            }
            Err(_) => {
                failed_count = failed_count.saturating_add(1);
            }
        }
    }
    (moved_pairs, failed_count)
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
    let reverse_moves: Vec<(PathBuf, PathBuf)> = moved_pairs
        .iter()
        .rev()
        .map(|(original, destination)| (destination.clone(), original.clone()))
        .collect();
    cx.spawn(async move |cx| {
        let (restored_pairs, _failed) = cx
            .background_executor()
            .spawn(async move { run_batch_moves(&catalog, &reverse_moves) })
            .await;
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.apply_batch_renames_to_ui(&restored_pairs, cx);
                view.pending_notifications
                    .push(notifications::batch_sort_undone(restored_pairs.len()));
                cx.notify();
            });
        });
    })
    .detach();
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
