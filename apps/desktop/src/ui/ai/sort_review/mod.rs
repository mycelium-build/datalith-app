//! Batch sort review popup:
//! displays live/completed sort results in a 3-column table (File, Result, Undo/Restore)
//! with quick-pick candidate buttons for undecided notes and a bottom Apply bar.
//! Closing the popup keeps the staged results
//! and the permanent notification so the user can reopen and apply at any time.

mod apply;
mod confirm;
mod render;
mod state;

use std::path::PathBuf;

use gpui_kit::{Context, Window};

use crate::ui::{DatalithView, notifications};

pub use confirm::BatchSortConfirm;
pub use state::{BatchRowStatus, BatchSortState};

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
}
