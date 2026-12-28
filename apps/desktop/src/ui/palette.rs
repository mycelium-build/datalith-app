use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::base::Disableable as _;
use gpui_kit::base::actions::{Cancel, SelectDown, SelectUp};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, VirtualListScrollHandle,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex, v_virtual_list,
};
use gpui_kit::{
    AnyElement, App, AppContext, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    HighlightStyle, Hsla, InteractiveElement, IntoElement, KeyBinding, ParentElement, Pixels,
    ScrollStrategy, SharedString, Size, StatefulInteractiveElement, Styled, StyledText,
    Subscription, Task, Window, actions, div, px, size,
};

use datalith_ai::{SearchConfig, SearchOverrides, search_vault};
use datalith_ui::modal::Dialog;
use datalith_vault::VaultCatalog;
use datalith_vault::path::display_name;
use datalith_vault::search::{SearchHit, SearchMode, picker};

use crate::app::vectors;
use crate::ui::DatalithView;

const PALETTE_CONTEXT: &str = "Palette";

actions!(
    palette,
    [
        #[derive(Eq)]
        CycleSearchMode,
        #[derive(Eq)]
        CycleSearchModePrev,
    ]
);
const BORDER_WIDTH: f32 = 2.0;
const MIN_SEARCH_QUERY_LENGTH: usize = 3;
const ASYNC_SEARCH_DEBOUNCE_MS: u64 = 300;
const PALETTE_WIDTH: f32 = 600.0;
const SEARCH_ITEM_HEIGHT: f32 = 56.0;
const QUICK_SWITCHER_ITEM_HEIGHT: f32 = 28.0;
const PALETTE_MAX_HEIGHT: f32 = 400.0;
const SNIPPET_INDENT: f32 = 20.0;
const SCORE_HIGH_RATIO: f32 = 0.66;
const SCORE_MEDIUM_RATIO: f32 = 0.33;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Search,
    QuickSwitcher,
}

#[allow(clippy::struct_excessive_bools)]
pub struct Palette {
    pub(crate) kind: PaletteKind,
    switching_from: Option<PaletteKind>,
    opener: Option<FocusHandle>,
    pub(crate) open: bool,
    pub(crate) needs_focus: bool,
    pub(crate) input: Entity<InputState>,
    pub(crate) selected: Option<usize>,
    pub(crate) search_mode: SearchMode,
    pub(crate) vector_db_available: bool,
    availability_task: Task<()>,
    pub(crate) search_loading: bool,
    pub(crate) search_error: Option<String>,
    search_generation: u64,
    search_task: Task<()>,
    pub(crate) search_query: SharedString,
    pub(crate) search_results: Vec<SearchHit>,
    pub(crate) qs_query: SharedString,
    pub(crate) quick_switcher_entries: Vec<picker::QuickSwitcherEntry>,
    item_sizes: Vec<Size<Pixels>>,
    scroll_handle: VirtualListScrollHandle,
}

fn score_color(cx: &Context<DatalithView>, score: f32, max_score: f32) -> Hsla {
    let ratio = if max_score > 0.0 {
        (score / max_score).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if ratio >= SCORE_HIGH_RATIO {
        cx.theme().success
    } else if ratio >= SCORE_MEDIUM_RATIO {
        cx.theme().warning
    } else {
        cx.theme().info
    }
}

fn score_badge(score: f32, color: Hsla) -> impl IntoElement {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .flex_shrink_0()
        .bg(color.opacity(0.15))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(format!("{score:.2}"))
}

fn snippet_highlight(cx: &Context<DatalithView>) -> HighlightStyle {
    HighlightStyle {
        background_color: Some(cx.theme().warning.opacity(0.3)),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    }
}

fn render_search_hit(
    view: &DatalithView,
    hit: &SearchHit,
    index: usize,
    selected: bool,
    max_score: f32,
    cx: &Context<DatalithView>,
) -> AnyElement {
    let file_name = display_name(&hit.path).to_string();
    let file_icon = view.registry.config_for(Some(hit.path.as_path())).icon;
    let bg = if selected {
        cx.theme().muted
    } else {
        Hsla::default()
    };
    let path = hit.path.clone();
    let score = hit.score;
    let color = score_color(cx, score, max_score);
    let highlight = snippet_highlight(cx);
    let highlights: Vec<_> = hit
        .highlights
        .iter()
        .cloned()
        .map(|range| (range, highlight))
        .collect();
    let snippet = StyledText::new(hit.snippet.clone()).with_highlights(highlights);

    div()
        .px_2()
        .py_1()
        .h(px(SEARCH_ITEM_HEIGHT))
        .bg(bg)
        .hover(|s| s.bg(cx.theme().muted))
        .cursor_pointer()
        .id(ElementId::Name(format!("result-{index}").into()))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.palette.close();
            view.open_file(path.clone(), false, window, cx);
        }))
        .child(
            v_flex()
                .gap_0p5()
                .w_full()
                .min_w_0()
                .justify_center()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .w_full()
                        .min_w_0()
                        .child(Icon::new(file_icon).size_3())
                        .child(div().flex_1().min_w_0().truncate().child(file_name))
                        .child(score_badge(score, color)),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(px(SNIPPET_INDENT))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(snippet),
                ),
        )
        .into_any_element()
}

/// Binds the palette's navigation keys, which aren't customizable. They sit
/// above its text field, which lets these keys through.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some(PALETTE_CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(PALETTE_CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(PALETTE_CONTEXT)),
        KeyBinding::new("tab", CycleSearchMode, Some(PALETTE_CONTEXT)),
        KeyBinding::new("shift-tab", CycleSearchModePrev, Some(PALETTE_CONTEXT)),
    ]);
}

impl Palette {
    fn move_selection(&mut self, down: bool) {
        let count = match self.kind {
            PaletteKind::Search => self.search_results.len(),
            PaletteKind::QuickSwitcher => self.quick_switcher_entries.len(),
        };
        if count > 0
            && let Some(next) = picker::nav_idx(down, self.selected, count)
        {
            self.selected = Some(next);
            self.scroll_to(next);
        }
    }

    #[must_use]
    pub(crate) fn new(window: &mut Window, cx: &mut Context<DatalithView>) -> Self {
        Self {
            kind: PaletteKind::Search,
            open: false,
            needs_focus: false,
            switching_from: None,
            opener: None,
            search_mode: SearchMode::Text,
            vector_db_available: false,
            availability_task: Task::ready(()),
            search_loading: false,
            search_error: None,
            search_generation: 0,
            search_task: Task::ready(()),
            search_query: SharedString::default(),
            qs_query: SharedString::default(),
            input: cx.new(|cx| InputState::new(window, cx).placeholder("Search files...")),
            selected: None,
            scroll_handle: VirtualListScrollHandle::new(),
            item_sizes: Vec::new(),
            search_results: Vec::new(),
            quick_switcher_entries: Vec::new(),
        }
    }

    pub(crate) fn open_as(&mut self, kind: PaletteKind) {
        self.switching_from = (self.kind != kind).then_some(self.kind);
        self.kind = kind;
        self.open = true;
        self.needs_focus = true;
        self.selected = if kind == PaletteKind::QuickSwitcher {
            Some(0)
        } else {
            None
        };
        self.item_sizes.clear();
    }

    fn close(&mut self) {
        self.open = false;
        self.needs_focus = false;
        self.opener = None;
        self.search_loading = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_task = Task::ready(());
    }

    pub(crate) const fn set_vector_db_available(&mut self, available: bool) {
        self.vector_db_available = available;
        if !available {
            self.search_mode = SearchMode::Text;
        }
    }

    pub(crate) fn refresh_vector_availability(
        &mut self,
        catalog: Option<&VaultCatalog>,
        cx: &Context<DatalithView>,
    ) {
        let Some(catalog) = catalog else {
            self.availability_task = Task::ready(());
            self.set_vector_db_available(false);
            return;
        };
        let root = catalog.root();
        let expected_root = root.clone();
        self.availability_task = cx.spawn(async move |this, cx| {
            let available = cx
                .background_executor()
                .spawn(async move { vectors::has_active_vector_db(&root) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.root_path.as_deref() == Some(expected_root.as_path())
                    && view.palette.vector_db_available != available
                {
                    view.palette.set_vector_db_available(available);
                    cx.notify();
                }
            });
        });
    }

    pub(crate) fn set_search_mode(
        &mut self,
        mode: SearchMode,
        catalog: Option<&VaultCatalog>,
        cx: &mut Context<DatalithView>,
    ) {
        if mode != SearchMode::Text && !self.vector_db_available {
            return;
        }
        if self.search_mode == mode {
            return;
        }
        self.search_mode = mode;
        let query = self.search_query.clone();
        self.search_with_debounce(catalog, &query, Duration::ZERO, cx);
        cx.notify();
    }

    pub(crate) fn cycle_search_mode(
        &mut self,
        reverse: bool,
        catalog: Option<&VaultCatalog>,
        cx: &mut Context<DatalithView>,
    ) {
        if !self.vector_db_available {
            return;
        }
        let next = next_search_mode(self.search_mode, reverse);
        self.set_search_mode(next, catalog, cx);
    }

    pub(crate) fn search(
        &mut self,
        catalog: Option<&VaultCatalog>,
        query: &SharedString,
        cx: &Context<DatalithView>,
    ) {
        self.search_with_debounce(
            catalog,
            query,
            Duration::from_millis(ASYNC_SEARCH_DEBOUNCE_MS),
            cx,
        );
    }

    fn search_with_debounce(
        &mut self,
        catalog: Option<&VaultCatalog>,
        query: &SharedString,
        debounce: Duration,
        cx: &Context<DatalithView>,
    ) {
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        self.search_task = Task::ready(());
        self.search_error = None;

        let trimmed = query.trim().to_string();
        if trimmed.len() < MIN_SEARCH_QUERY_LENGTH {
            self.search_loading = false;
            self.search_results.clear();
            self.item_sizes.clear();
            return;
        }

        let Some(catalog) = catalog.cloned() else {
            self.search_loading = false;
            self.search_results.clear();
            self.item_sizes.clear();
            return;
        };

        let mode = if self.vector_db_available {
            self.search_mode
        } else {
            SearchMode::Text
        };

        if mode == SearchMode::Text {
            self.search_loading = false;
            let limit = configured_search_limit(&catalog);
            self.search_results = catalog.search_text(&trimmed, limit);
            self.item_sizes =
                vec![size(px(PALETTE_WIDTH), px(SEARCH_ITEM_HEIGHT)); self.search_results.len()];
            return;
        }

        self.search_loading = true;
        self.search_task = cx.spawn(async move |this, cx| {
            if !debounce.is_zero() {
                cx.background_executor().timer(debounce).await;
            }
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let root = catalog.root();
                    let config = SearchConfig::load(Some(&root), &SearchOverrides::default())?;
                    search_vault(&catalog, &config, mode, &trimmed, None, None)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.palette.search_generation != generation {
                    return;
                }
                view.palette.search_loading = false;
                match outcome {
                    Ok(hits) => {
                        view.palette.search_error = None;
                        view.palette.item_sizes =
                            vec![size(px(PALETTE_WIDTH), px(SEARCH_ITEM_HEIGHT)); hits.len()];
                        view.palette.search_results = hits;
                        view.palette.selected = None;
                    }
                    Err(error) => {
                        view.palette.search_results.clear();
                        view.palette.item_sizes.clear();
                        view.palette.search_error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        });
    }

    pub(crate) fn refresh_quick_switcher(
        &mut self,
        catalog: Option<&VaultCatalog>,
        open_files: &[PathBuf],
        query: &SharedString,
    ) {
        let all_files =
            catalog.map_or_default(|catalog| picker::collect_from_paths(catalog.paths()));
        self.quick_switcher_entries = picker::filter(&all_files, open_files, query);
        self.item_sizes = vec![
            size(px(PALETTE_WIDTH), px(QUICK_SWITCHER_ITEM_HEIGHT));
            self.quick_switcher_entries.len()
        ];
    }

    pub(crate) fn refresh(
        &mut self,
        catalog: Option<&VaultCatalog>,
        open_files: &[PathBuf],
        cx: &Context<DatalithView>,
    ) {
        match self.kind {
            PaletteKind::Search => {
                let query = self.search_query.clone();
                self.search(catalog, &query, cx);
            }
            PaletteKind::QuickSwitcher => {
                let query = self.qs_query.clone();
                self.refresh_quick_switcher(catalog, open_files, &query);
            }
        }
    }

    pub(crate) fn scroll_to(&self, index: usize) {
        self.scroll_handle
            .scroll_to_item(index, ScrollStrategy::Nearest);
    }

    fn render_results(&self, cx: &Context<DatalithView>) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let kind = self.kind;
        let item_sizes = self.item_sizes.clone();
        let max_score = self
            .search_results
            .iter()
            .map(|hit| hit.score)
            .fold(0.0_f32, f32::max);

        v_virtual_list(
            entity,
            "palette-results",
            item_sizes.into(),
            move |view, visible_range, _, cx| {
                let selected_idx = view.palette.selected;
                visible_range
                    .map(move |i| match kind {
                        PaletteKind::Search => {
                            let Some(hit) = view.palette.search_results.get(i) else {
                                return div().into_any_element();
                            };
                            render_search_hit(view, hit, i, Some(i) == selected_idx, max_score, cx)
                        }
                        PaletteKind::QuickSwitcher => {
                            let Some(entry) = view.palette.quick_switcher_entries.get(i) else {
                                return div().into_any_element();
                            };
                            let bg = if Some(i) == selected_idx {
                                cx.theme().muted
                            } else {
                                gpui_kit::Hsla::default()
                            };
                            let path = entry.path.clone();
                            let name = entry.name.clone();
                            let file_icon = view.registry.config_for(Some(&path)).icon;
                            let open_label = if entry.open {
                                Some(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("open"),
                                )
                            } else {
                                None
                            };
                            div()
                                .px_2()
                                .h(px(QUICK_SWITCHER_ITEM_HEIGHT))
                                .bg(bg)
                                .hover(|s| s.bg(cx.theme().muted))
                                .cursor_pointer()
                                .id(ElementId::Name(format!("qs-{i}").into()))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.palette.close();
                                    view.open_file(path.clone(), false, window, cx);
                                }))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(Icon::new(file_icon).size_3())
                                        .child(name)
                                        .child(div().flex_1())
                                        .children(open_label),
                                )
                                .into_any_element()
                        }
                    })
                    .collect()
            },
        )
        .track_scroll(&self.scroll_handle)
        .h(px(PALETTE_MAX_HEIGHT))
    }

    pub(crate) fn render_overlay(&self, cx: &Context<DatalithView>) -> impl IntoElement + use<> {
        let input = self.input.clone();
        let focus_handle = input.read(cx).focus_handle(cx);

        Dialog::new(
            "palette",
            &focus_handle,
            |view: &mut DatalithView, window, cx| view.dismiss_palette(window, cx),
        )
        .w(px(PALETTE_WIDTH))
        .padded(false)
        .child(
            v_flex()
                .overflow_hidden()
                .key_context(PALETTE_CONTEXT)
                .on_action(cx.listener(|view, _: &CycleSearchMode, _, cx| {
                    if view.palette.kind == PaletteKind::Search {
                        let catalog = view.vault_catalog.clone();
                        view.palette.cycle_search_mode(false, catalog.as_ref(), cx);
                    } else {
                        cx.propagate();
                    }
                }))
                .on_action(cx.listener(|view, _: &CycleSearchModePrev, _, cx| {
                    if view.palette.kind == PaletteKind::Search {
                        let catalog = view.vault_catalog.clone();
                        view.palette.cycle_search_mode(true, catalog.as_ref(), cx);
                    } else {
                        cx.propagate();
                    }
                }))
                .on_action(cx.listener(|view, _: &SelectUp, _, cx| {
                    view.palette.move_selection(false);
                    cx.notify();
                }))
                .on_action(cx.listener(|view, _: &SelectDown, _, cx| {
                    view.palette.move_selection(true);
                    cx.notify();
                }))
                .on_action(cx.listener(|view, _: &Cancel, window, cx| {
                    view.dismiss_palette(window, cx);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .pr_2()
                        .border_b(px(BORDER_WIDTH))
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&input).appearance(false)),
                        )
                        .children(
                            (self.kind == PaletteKind::Search).then(|| self.render_mode_toggle(cx)),
                        ),
                )
                .child(self.render_palette_body(cx)),
        )
        .render(cx)
    }

    fn render_mode_toggle(&self, cx: &Context<DatalithView>) -> impl IntoElement {
        let available = self.vector_db_available;
        let current = self.search_mode;
        h_flex()
            .gap_1()
            .flex_shrink_0()
            .child(mode_button(
                "palette-mode-text",
                "Text",
                SearchMode::Text,
                current,
                true,
                cx,
            ))
            .child(mode_button(
                "palette-mode-hybrid",
                "Hybrid",
                SearchMode::Hybrid,
                current,
                available,
                cx,
            ))
            .child(mode_button(
                "palette-mode-semantic",
                "Semantic",
                SearchMode::Semantic,
                current,
                available,
                cx,
            ))
    }

    fn render_palette_body(&self, cx: &Context<DatalithView>) -> AnyElement {
        let (query, has_results) = match self.kind {
            PaletteKind::Search => (self.search_query.trim(), !self.search_results.is_empty()),
            PaletteKind::QuickSwitcher => (
                self.qs_query.trim(),
                !self.quick_switcher_entries.is_empty(),
            ),
        };
        if query.is_empty() {
            return match self.kind {
                PaletteKind::Search => {
                    Self::render_body_hint(cx, "Start typing to search your vault")
                        .into_any_element()
                }
                PaletteKind::QuickSwitcher if has_results => {
                    self.render_results(cx).into_any_element()
                }
                PaletteKind::QuickSwitcher => {
                    Self::render_body_hint(cx, "No files open in this vault").into_any_element()
                }
            };
        }
        if self.kind == PaletteKind::Search && query.len() < MIN_SEARCH_QUERY_LENGTH {
            return Self::render_body_hint(cx, "Keep typing to search").into_any_element();
        }
        if self.kind == PaletteKind::Search && self.search_loading {
            return Self::render_body_hint(cx, "Searching…").into_any_element();
        }
        if self.kind == PaletteKind::Search
            && let Some(error) = &self.search_error
        {
            return v_flex()
                .h(px(PALETTE_MAX_HEIGHT))
                .px_4()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger_foreground)
                        .child(error.clone()),
                )
                .into_any_element();
        }
        if !has_results {
            return Self::render_body_hint(cx, "No files match your query").into_any_element();
        }
        self.render_results(cx).into_any_element()
    }

    fn render_body_hint(cx: &Context<DatalithView>, hint: &'static str) -> impl IntoElement {
        v_flex()
            .h(px(PALETTE_MAX_HEIGHT))
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(hint),
            )
    }

    pub(crate) fn input_subscription(
        input: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<DatalithView>,
    ) -> Subscription {
        cx.subscribe_in(
            input,
            window,
            |view: &mut DatalithView,
             input: &Entity<InputState>,
             event: &InputEvent,
             window: &mut Window,
             cx: &mut Context<DatalithView>| {
                match event {
                    InputEvent::Change => {
                        let value = input.read(cx).value();
                        let trimmed_is_empty = value.trim().is_empty();
                        match view.palette.kind {
                            PaletteKind::Search => {
                                view.palette.search_query = value.clone();
                                let catalog = view.vault_catalog.clone();
                                view.palette.search(catalog.as_ref(), &value, cx);
                            }
                            PaletteKind::QuickSwitcher => {
                                view.palette.qs_query = value.clone();
                                let open_paths = view.tabs.open_paths();
                                view.palette.refresh_quick_switcher(
                                    view.vault_catalog.as_ref(),
                                    &open_paths,
                                    &value,
                                );
                            }
                        }
                        view.palette.selected = match view.palette.kind {
                            PaletteKind::Search if !trimmed_is_empty => None,
                            PaletteKind::QuickSwitcher
                                if view.palette.quick_switcher_entries.is_empty() =>
                            {
                                None
                            }
                            _ => Some(0),
                        };
                        cx.notify();
                    }
                    InputEvent::PressEnter { secondary, .. } => {
                        let open_path = match view.palette.kind {
                            PaletteKind::Search => view
                                .palette
                                .selected
                                .and_then(|i| view.palette.search_results.get(i))
                                .map(|hit| hit.path.clone()),
                            PaletteKind::QuickSwitcher => view
                                .palette
                                .selected
                                .and_then(|i| view.palette.quick_switcher_entries.get(i))
                                .map(|e| e.path.clone()),
                        };
                        if let Some(path) = open_path {
                            view.palette.close();
                            view.open_file(path, *secondary, window, cx);
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            },
        )
    }

    pub(crate) fn focus_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
        vault_catalog: Option<&VaultCatalog>,
        open_files: &[PathBuf],
    ) {
        let placeholder = match self.kind {
            PaletteKind::Search => "Search files...",
            PaletteKind::QuickSwitcher => "Switch files...",
        };
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
        });
        if let Some(from) = self.switching_from.take() {
            let current = self.input.read(cx).value();
            match from {
                PaletteKind::Search => self.search_query = current,
                PaletteKind::QuickSwitcher => self.qs_query = current,
            }
        }

        let restored = match self.kind {
            PaletteKind::Search => self.search_query.clone(),
            PaletteKind::QuickSwitcher => self.qs_query.clone(),
        };
        self.input.update(cx, |input, cx| {
            input.set_value(restored, window, cx);
        });
        match self.kind {
            PaletteKind::Search => {
                self.refresh_vector_availability(vault_catalog, cx);
                let query = self.search_query.clone();
                self.search(vault_catalog, &query, cx);
                if self.search_query.trim().is_empty() {
                    self.selected = Some(0);
                } else {
                    self.selected = None;
                }
            }
            PaletteKind::QuickSwitcher => {
                let query = self.qs_query.clone();
                self.refresh_quick_switcher(vault_catalog, open_files, &query);
                self.selected = if self.quick_switcher_entries.is_empty() {
                    None
                } else {
                    Some(0)
                };
            }
        }
        self.opener = window.focused(cx);
        self.input.focus_handle(cx).focus(window, cx);
        self.needs_focus = false;
    }
}

impl DatalithView {
    pub(crate) fn dismiss_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette.open {
            return;
        }
        let opener = self.palette.opener.take();
        self.palette.close();
        if let Some(opener) =
            opener.filter(|handle| self.workspace_focus_handle.contains(handle, window))
        {
            opener.focus(window, cx);
        } else {
            self.focus_active_tab(window, cx);
        }
        cx.notify();
    }
}

const fn next_search_mode(current: SearchMode, reverse: bool) -> SearchMode {
    match (current, reverse) {
        (SearchMode::Text, false) | (SearchMode::Semantic, true) => SearchMode::Hybrid,
        (SearchMode::Hybrid, false) | (SearchMode::Text, true) => SearchMode::Semantic,
        (SearchMode::Semantic, false) | (SearchMode::Hybrid, true) => SearchMode::Text,
    }
}

fn configured_search_limit(catalog: &VaultCatalog) -> usize {
    let root = catalog.root();
    vectors::cached_search_config(&root).settings.limit
}

fn mode_button(
    id: &'static str,
    label: &'static str,
    mode: SearchMode,
    current: SearchMode,
    enabled: bool,
    cx: &Context<DatalithView>,
) -> Button {
    let active = current == mode;
    let button = Button::new(id)
        .xsmall()
        .label(label)
        .aria_selected(active)
        .tab_stop(false)
        .disabled(!enabled)
        .on_click(cx.listener(move |view, _, _, cx| {
            let catalog = view.vault_catalog.clone();
            view.palette.set_search_mode(mode, catalog.as_ref(), cx);
        }));
    let button = if active {
        button.primary()
    } else {
        button.ghost()
    };
    if enabled {
        button
    } else {
        button.tooltip("Configure an embedding model and build a vector DB in Settings → Search")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_search_modes_forward_and_backward() {
        assert_eq!(
            next_search_mode(SearchMode::Text, false),
            SearchMode::Hybrid
        );
        assert_eq!(
            next_search_mode(SearchMode::Hybrid, false),
            SearchMode::Semantic
        );
        assert_eq!(
            next_search_mode(SearchMode::Semantic, false),
            SearchMode::Text
        );

        assert_eq!(
            next_search_mode(SearchMode::Text, true),
            SearchMode::Semantic
        );
        assert_eq!(
            next_search_mode(SearchMode::Semantic, true),
            SearchMode::Hybrid
        );
        assert_eq!(next_search_mode(SearchMode::Hybrid, true), SearchMode::Text);
    }
}
