//! Pre-batch confirmation dialog showing note count and batch cap before queueing model calls.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{
    AnyElement, Context, FocusHandle, IntoElement, ParentElement, Styled, Window, div, rems,
};

use datalith_ui::modal::Dialog;
use datalith_vault::VaultCatalog;

use crate::ui::DatalithView;

/// Pending confirmation before starting a batch sort (shows note count and cap).
pub struct BatchSortConfirm {
    /// Batch title passed to [`super::BatchSortState`] once confirmed.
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
}

fn note_count_label(count: usize) -> String {
    if count == 1 {
        "1 note".to_string()
    } else {
        format!("{count} notes")
    }
}
