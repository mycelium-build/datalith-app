//! Rendering for the batch sort review table overlay.

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    px, rems,
};

use datalith_ai::UndecidedReason;
use datalith_ui::modal::Dialog;

use super::state::{BatchRowStatus, BatchSortRow};
use crate::ui::DatalithView;

impl DatalithView {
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
