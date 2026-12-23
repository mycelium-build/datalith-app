use super::{DatalithView, PendingOpen};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, WindowExt,
    button::{Button, ButtonVariants as _},
    h_flex,
    resizable::{h_resizable, resizable_panel},
    v_flex,
};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::keymap;
use crate::ui::monolith::monolith_mark;
use datalith_ui::icons::DatalithIcon;

const SIDEBAR_WIDTH: f32 = 260.0;
const GLYPH_CELL: f32 = 4.0;

fn quick_start_shortcuts() -> String {
    let registry = keymap::ShortcutRegistry::new();
    let label = |id| keymap::display_binding_or_unbound(registry.binding_for(id));
    format!(
        "{} search  ·  {} new tab  ·  {} focus sidebar",
        label("search-files"),
        label("new-tab"),
        label("focus-sidebar"),
    )
}

impl Render for DatalithView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.palette.needs_focus {
            let open_paths = self.tabs.open_paths();
            self.palette
                .focus_input(window, cx, self.vault_catalog.as_ref(), &open_paths);
        }

        if self.startup.is_none() {
            for notification in self.pending_notifications.drain(..) {
                window.push_notification(notification, cx);
            }
        }

        for path in std::mem::take(&mut self.pending_external_updates) {
            let handlers = self
                .tabs
                .handlers_for_path(&path)
                .cloned()
                .collect::<Vec<_>>();
            for handler in handlers {
                handler.update(cx, |handler, cx| {
                    if let Err(error) = handler.reload_from_disk(&path, window, cx) {
                        eprintln!("Failed to reload {}: {error}", path.display());
                    }
                });
            }
        }

        if self.focus_sidebar_requested {
            self.focus_sidebar_requested = false;
            self.focus_sidebar(window, cx);
        }

        if self.focus_editor_requested {
            self.focus_editor_requested = false;
            self.focus_active_tab(window, cx);
        }

        // The tree selection follows the active document, however it opened.
        let active_path = self.tabs.active_path().map(std::path::Path::to_path_buf);
        if active_path != self.revealed_active_path {
            if let Some(path) = &active_path {
                self.select_in_sidebar(path, cx);
            }
            self.revealed_active_path = active_path;
        }

        if self.rename_target.is_none()
            && let Some(pending_open) = self.pending_open.take()
        {
            match pending_open {
                PendingOpen::Open(path) => self.open_file(path, true, window, cx),
                PendingOpen::Created(path) => self.open_created_file(path, window, cx),
            }
        }

        if let Some(action) = self.pending_navigation.take() {
            match action {
                super::tabs::NavigationAction::GoBack => self.go_back(window, cx),
                super::tabs::NavigationAction::GoForward => self.go_forward(window, cx),
            }
        }

        self.ensure_dialogs(window, cx);

        let mut layout = h_flex().flex_1().min_h_0().relative();

        layout = layout.child(
            h_resizable("datalith-main-layout")
                .child(
                    resizable_panel()
                        .size(px(SIDEBAR_WIDTH))
                        .size_range(px(180.)..px(500.))
                        .flex_none()
                        .child(self.render_sidebar(window, cx)),
                )
                .child(resizable_panel().child(self.render_editor_pane(cx))),
        );

        layout = self.attach_overlays(layout, cx);

        let vault_selector = self.vault_selector_focus_handle.clone();
        v_flex()
            .track_focus(&self.workspace_focus_handle)
            .on_action(
                move |_: &crate::app::actions::OpenVaultSelector, window, cx| {
                    vault_selector.dispatch_action(
                        &gpui_kit::base::actions::Confirm { secondary: false },
                        window,
                        cx,
                    );
                },
            )
            .key_context(keymap::WORKSPACE_CONTEXT)
            .size_full()
            .relative()
            .child(super::title_bar::render(
                (!cfg!(target_os = "macos")).then(|| self.app_menu_bar.clone()),
                self.update_control.clone(),
                window,
                cx,
            ))
            .child(layout.children(self.startup.clone()))
    }
}

impl DatalithView {
    /// Build the pending modal dialogs that need a window during render.
    fn ensure_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_purpose_edit(window, cx);
        self.ensure_batch_sort_confirm(window, cx);
        let vault_root = self.root_path.clone();
        self.settings
            .ensure_ai_edits(vault_root.as_deref(), window, cx);
    }

    fn attach_overlays(&self, mut layout: gpui_kit::Div, cx: &Context<Self>) -> gpui_kit::Div {
        if self.palette.open {
            layout = layout.child(self.palette.render_overlay(cx));
        }
        if self.settings.open {
            layout = layout.child(self.settings.render_overlay(cx));
        }
        if self.licenses.is_open() {
            layout = layout.child(self.licenses.render_overlay(cx));
        }
        if self.purpose_edit.is_some() {
            layout = layout.child(self.render_purpose_overlay(cx));
        }
        if self.batch_sort.as_ref().is_some_and(|batch| batch.open) {
            layout = layout.child(self.render_batch_sort_overlay(cx));
        }
        if self.pending_batch_confirm.is_some() {
            layout = layout.child(self.render_batch_sort_confirm_overlay(cx));
        }
        layout
    }

    fn render_editor_pane(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .overflow_hidden()
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _window, cx| {
                // Dragging out of the sidebar clears its drop highlight.
                this.clear_drag_target(cx);
            }))
            .child(self.render_editor(cx))
    }

    fn render_empty_logo(cx: &Context<Self>) -> impl IntoElement {
        div()
            .opacity(0.24)
            .child(monolith_mark(GLYPH_CELL, cx.theme().foreground).monochrome())
    }

    fn render_empty_hint(cx: &Context<Self>, hint: &'static str) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_5()
            .child(Self::render_empty_logo(cx))
            .child(div().text_color(cx.theme().muted_foreground).child(hint))
    }

    fn render_quick_start(cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .flex_1()
            .size_full()
            .items_center()
            .justify_center()
            .gap_10()
            .child(
                v_flex()
                    .items_center()
                    .gap_4()
                    .child(Self::render_empty_logo(cx))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child("Start writing"),
                    ),
            )
            .child(
                v_flex()
                    .items_center()
                    .gap_6()
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Plus)
                                    .size_5()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                h_flex()
                                    .gap_3()
                                    .child(Self::quick_create_button(
                                        "note",
                                        "New note",
                                        "md",
                                        DatalithIcon::Note,
                                        cx,
                                    ))
                                    .child(Self::quick_create_button(
                                        "todo",
                                        "New todo",
                                        "todotxt",
                                        DatalithIcon::Todo,
                                        cx,
                                    ))
                                    .child(Self::quick_create_button(
                                        "base",
                                        "New base",
                                        "base",
                                        DatalithIcon::Base,
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground.opacity(0.7))
                            .child(quick_start_shortcuts()),
                    ),
            )
    }

    fn quick_create_button(
        id: &'static str,
        label: &'static str,
        extension: &'static str,
        icon: DatalithIcon,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        Button::new(id)
            .ghost()
            .small()
            .icon(Icon::new(icon))
            .label(label)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.create_quick_file(extension, cx);
            }))
    }

    fn render_path_breadcrumb(&self, cx: &Context<Self>) -> AnyElement {
        let (Some(path), Some(root)) = (self.tabs.active_path(), self.root_path.as_deref()) else {
            return div().into_any_element();
        };
        let relative = path.strip_prefix(root).unwrap_or(path);
        let components = relative.components().collect::<Vec<_>>();
        if components.is_empty() {
            return div().into_any_element();
        }

        let muted = cx.theme().muted_foreground;
        let foreground = cx.theme().foreground;
        let last_index = components.len().saturating_sub(1);
        let mut crumbs = Vec::with_capacity(components.len().saturating_mul(2));
        let mut cumulative = root.to_path_buf();

        for (index, component) in components.iter().enumerate() {
            cumulative.push(component.as_os_str());
            if index > 0 {
                crumbs.push(
                    div()
                        .flex_shrink_0()
                        .text_color(muted.opacity(0.6))
                        .child("›")
                        .into_any_element(),
                );
            }

            let is_last = index == last_index;
            let label = component.as_os_str().to_string_lossy().to_string();
            let mut crumb = div()
                .id(("path-crumb", index))
                .min_w_0()
                .truncate()
                .child(label);
            if is_last {
                let file = cumulative.clone();
                crumb = crumb
                    .cursor_pointer()
                    .hover(move |style| style.text_color(foreground).underline())
                    .on_click(
                        cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
                            this.start_inline_rename(&file, window, cx);
                        }),
                    );
            } else {
                let folder = cumulative.clone();
                crumb = crumb
                    .cursor_pointer()
                    .hover(move |style| style.text_color(foreground).underline())
                    .on_click(
                        cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
                            this.reveal_in_sidebar(&folder, window, cx);
                        }),
                    );
            }
            crumbs.push(crumb.into_any_element());
        }

        h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap_1()
            .px_4()
            .py_1()
            .text_xs()
            .text_color(muted)
            .children(crumbs)
            .into_any_element()
    }

    fn render_editor(&self, cx: &Context<Self>) -> impl IntoElement {
        let read_only = self
            .root_path
            .as_deref()
            .is_some_and(datalith_vault::source::is_read_only);
        if self.tabs.is_empty() {
            return if self.root_path.is_none() {
                Self::render_empty_hint(cx, "Select a folder from the vault selector")
                    .into_any_element()
            } else if read_only {
                Self::render_empty_hint(cx, "Open a personal vault to create notes")
                    .into_any_element()
            } else {
                Self::render_quick_start(cx).into_any_element()
            };
        }

        let Some(active_tab) = self.tabs.active() else {
            return div().size_full().into_any_element();
        };
        let content = match active_tab {
            super::tabs::Tab::Document(tab) if tab.path().is_none() => {
                if read_only {
                    Self::render_empty_hint(cx, "Open a personal vault to create notes")
                        .into_any_element()
                } else {
                    Self::render_quick_start(cx).into_any_element()
                }
            }
            super::tabs::Tab::Document(tab) => tab.handler().clone().into_any_element(),
            super::tabs::Tab::Theme { editor, .. } => editor.clone().into_any_element(),
            super::tabs::Tab::Shortcuts(view) => view.clone().into_any_element(),
        };

        v_flex()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(self.render_tab_bar(cx))
            .child(self.render_path_breadcrumb(cx))
            .child(div().flex_1().min_h_0().overflow_hidden().child(content))
            .into_any_element()
    }
}
