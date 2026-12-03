use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{EditorState, InputEvent, Rope, RopeExt};
use gpui_kit::{
    Anchor, AppContext as _, Context, Empty, Entity, EntityInputHandler as _, Focusable as _,
    HighlightStyle, InteractiveElement as _, IntoElement, MouseButton, ParentElement, Point,
    Render, Styled, StyledText, Subscription, Task, Window, anchored, deferred, div,
    prelude::FluentBuilder as _, px,
};

use datalith_vault::VaultCatalog;
use datalith_vault::catalog::WikiLinkMatch;

const MIN_QUERY_CHARS: usize = 3;
const MAX_SUGGESTIONS: usize = 16;
const MAX_VISIBLE_ITEMS: usize = 7;
const SUGGESTION_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(50);
const POPUP_WIDTH: f32 = 360.0;
const POPUP_MARGIN: f32 = 8.0;
const POPUP_GAP: f32 = 4.0;

struct WikiLink {
    query: String,
    replace_start: usize,
    replace_end: usize,
}

/// Suggests vault files while the user types the target of a `[[wiki link]]`.
pub(super) struct WikiLinkAutocomplete {
    input: Entity<EditorState>,
    source: PathBuf,
    catalog: VaultCatalog,
    items: Vec<WikiLinkMatch>,
    selected: usize,
    replace_range: Range<usize>,
    query: String,
    open: bool,
    query_generation: u64,
    query_task: Option<Task<()>>,
    _subscription: Subscription,
}

impl WikiLinkAutocomplete {
    /// Creates the autocomplete for `input`, resolving suggestions from `catalog`.
    ///
    /// `source` is the note being edited and is excluded from its own suggestions.
    pub(super) fn new(
        input: Entity<EditorState>,
        source: PathBuf,
        catalog: VaultCatalog,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription =
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => this.refresh(&input, cx),
                InputEvent::Blur | InputEvent::Focus => this.close(cx),
                InputEvent::PressEnter { .. } => {}
            });

        Self {
            input,
            source,
            catalog,
            items: Vec::new(),
            selected: 0,
            replace_range: 0..0,
            query: String::new(),
            open: false,
            query_generation: 0,
            query_task: None,
            _subscription: subscription,
        }
    }

    /// Replaces the catalog used for future suggestions.
    ///
    /// Any open popup is dismissed because its entries, query,
    /// and replacement range were produced from the previous catalog.
    pub(super) fn set_catalog(&mut self, catalog: VaultCatalog, cx: &mut Context<Self>) {
        self.catalog = catalog;
        self.close(cx);
    }

    fn refresh(&mut self, input: &Entity<EditorState>, cx: &mut Context<Self>) {
        let link = {
            let state = input.read(cx);
            wiki_link_at(state.text(), state.cursor())
        };
        let Some(link) = link else {
            self.close(cx);
            return;
        };
        if link.query.chars().count() < MIN_QUERY_CHARS {
            self.close(cx);
            return;
        }

        self.query_generation = self.query_generation.wrapping_add(1);
        let generation = self.query_generation;
        let catalog = self.catalog.clone();
        let source = self.source.clone();
        let query = link.query.clone();

        self.query_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SUGGESTION_DEBOUNCE).await;

            let items = cx
                .background_spawn(async move {
                    catalog.suggest_wiki_links(&query, Some(&source), MAX_SUGGESTIONS)
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.query_generation != generation {
                    return;
                }
                this.apply_suggestions(items, link, cx);
            });
        }));
    }

    fn apply_suggestions(
        &mut self,
        items: Vec<WikiLinkMatch>,
        link: WikiLink,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            self.open = false;
            self.items.clear();
            self.selected = 0;
            cx.notify();
            return;
        }

        let previous = self.items.get(self.selected).map(|item| item.path.clone());
        self.selected = previous
            .and_then(|path| items.iter().position(|item| item.path == path))
            .unwrap_or(0);
        self.items = items;
        self.replace_range = link.replace_start..link.replace_end;
        self.query = link.query;
        self.open = true;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.query_generation = self.query_generation.wrapping_add(1);
        self.query_task = None;
        if self.open || !self.items.is_empty() {
            self.open = false;
            self.items.clear();
            self.selected = 0;
            cx.notify();
        }
    }

    pub(super) fn handle_enter(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.open {
            return false;
        }
        self.accept(self.selected, window, cx);
        true
    }

    pub(super) fn handle_up(&mut self, _window: &Window, cx: &mut Context<Self>) -> bool {
        self.move_selection(-1, cx)
    }

    pub(super) fn handle_down(&mut self, _window: &Window, cx: &mut Context<Self>) -> bool {
        self.move_selection(1, cx)
    }

    pub(super) fn handle_escape(&mut self, _window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.open {
            return false;
        }
        self.close(cx);
        true
    }

    pub(super) fn handle_mouse_down(&mut self, _window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.open {
            return false;
        }
        self.close(cx);
        false
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        if !self.open || self.items.is_empty() {
            return false;
        }

        let last = self.items.len().saturating_sub(1);
        self.selected = if delta < 0 {
            self.selected.checked_sub(1).unwrap_or(last)
        } else if self.selected.saturating_add(1) < self.items.len() {
            self.selected.saturating_add(1)
        } else {
            0
        };
        cx.notify();
        true
    }

    fn accept(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        let current = {
            let state = self.input.read(cx);
            wiki_link_at(state.text(), state.cursor())
        };
        let Some(current) = current else {
            self.close(cx);
            return;
        };
        if current.query != self.query
            || current.replace_start != self.replace_range.start
            || current.replace_end != self.replace_range.end
        {
            self.close(cx);
            return;
        }

        let Some(item) = self.items.get(index).cloned() else {
            return;
        };
        let range = self.replace_range.clone();
        let original = {
            let state = self.input.read(cx);
            state.text().slice(range.clone()).to_string()
        };
        self.close(cx);

        let catalog = self.catalog.clone();
        let input = self.input.clone();
        let path = item.path;
        let label = item.label;
        cx.spawn_in(window, async move |_, cx| {
            let target = cx
                .background_spawn(async move { catalog.wiki_link_target(&path, &label) })
                .await;
            let new_text = format!("[[{target}]]");

            let _ = input.update_in(cx, |state, window, cx| {
                let current = state.text().slice(range.clone()).to_string();
                if current != original {
                    return;
                }
                let range_utf16 = {
                    let text = state.text();
                    text.offset_to_offset_utf16(range.start)..text.offset_to_offset_utf16(range.end)
                };
                state.replace_text_in_range(Some(range_utf16), &new_text, window, cx);
            });
        })
        .detach();
    }
}

impl Render for WikiLinkAutocomplete {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        if !self.open || self.items.is_empty() || !focused {
            return Empty.into_any_element();
        }

        let Some((position, flip_padding)) = popup_anchor(&self.input, window, cx) else {
            return Empty.into_any_element();
        };

        let theme = cx.theme();
        let popover_background = theme.popover;
        let foreground = theme.foreground;
        let muted = theme.muted_foreground;
        let border = theme.border;
        let selected_background = theme.accent.opacity(0.25);
        let hover_background = theme.accent.opacity(0.10);
        let highlight_color = theme.blue;
        let radius = theme.radius;

        let visible = visible_range(self.items.len(), self.selected);
        let (folder_query, name_query) = query_parts(&self.query);

        let mut rows = Vec::with_capacity(visible.len());
        for index in visible {
            let Some(item) = self.items.get(index) else {
                continue;
            };
            let selected = index == self.selected;
            let label_highlights = highlight_in(&item.label, name_query)
                .map_or_default(|range| vec![(range, highlight_style(highlight_color))]);
            let detail_highlights = item
                .detail
                .as_deref()
                .zip(folder_query)
                .and_then(|(detail, query)| highlight_in(detail, query))
                .map_or_default(|range| vec![(range, highlight_style(highlight_color))]);

            rows.push(
                div()
                    .id(("wikilink-suggestion", index))
                    .flex()
                    .flex_col()
                    .w_full()
                    .gap(px(1.))
                    .px_2()
                    .py_1()
                    .rounded(radius)
                    .when(selected, |this| this.bg(selected_background))
                    .hover(move |this| this.bg(hover_background))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.accept(index, window, cx);
                        }),
                    )
                    .child(div().w_full().min_w_0().truncate().child(
                        StyledText::new(item.label.clone()).with_highlights(label_highlights),
                    ))
                    .when_some(item.detail.clone(), move |this, detail| {
                        this.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(muted)
                                .child(StyledText::new(detail).with_highlights(detail_highlights)),
                        )
                    }),
            );
        }

        let popup = div()
            .id("wikilink-popup")
            .w(px(POPUP_WIDTH))
            .occlude()
            .overflow_hidden()
            .bg(popover_background)
            .text_color(foreground)
            .border_1()
            .border_color(border)
            .rounded(radius)
            .shadow_md()
            .p_1()
            .flex()
            .flex_col()
            .gap(px(1.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.close(cx);
            }))
            .children(rows);

        deferred(
            anchored()
                .position(position)
                .anchor(Anchor::TopLeft)
                .child(div().pb(flip_padding).child(popup)),
        )
        .into_any_element()
    }
}

fn visible_range(total: usize, selected: usize) -> Range<usize> {
    if total <= MAX_VISIBLE_ITEMS {
        return 0..total;
    }

    let start = selected
        .saturating_sub(MAX_VISIBLE_ITEMS / 2)
        .min(total.saturating_sub(MAX_VISIBLE_ITEMS));
    start..start.saturating_add(MAX_VISIBLE_ITEMS)
}

/// Returns the popup anchor in window coordinates (just below the caret)
// Cursor and viewport arithmetic below is bounded by the rendered viewport size, so it cannot overflow.
#[allow(clippy::arithmetic_side_effects)]
fn popup_anchor(
    input: &Entity<EditorState>,
    window: &Window,
    cx: &gpui_kit::App,
) -> Option<(Point<gpui_kit::Pixels>, gpui_kit::Pixels)> {
    let editor = input.read(cx);
    let (cursor_bounds, line_height) = editor.cursor_layout()?;
    let origin = editor.input_bounds().origin;
    let anchor = editor.scroll_offset() + cursor_bounds.origin - origin
        + Point::new(px(-4.), line_height + px(POPUP_GAP));

    let viewport = window.viewport_size();
    let margin = px(POPUP_MARGIN);
    let max_x = (viewport.width - px(POPUP_WIDTH + POPUP_MARGIN)).max(margin);

    // `anchored` positions in window coordinates and measures the real popup height
    // before deciding whether to flip it above the caret.
    let position = origin + anchor;
    let x = position.x.clamp(margin, max_x);
    Some((Point::new(x, position.y), line_height + px(2. * POPUP_GAP)))
}

fn highlight_style(color: gpui_kit::Hsla) -> HighlightStyle {
    HighlightStyle {
        color: Some(color),
        ..Default::default()
    }
}

fn query_parts(query: &str) -> (Option<&str>, &str) {
    query
        .rsplit_once('/')
        .map_or((None, query), |(folder, name)| {
            (Some(folder.rsplit('/').next().unwrap_or(folder)), name)
        })
}

fn highlight_in(text: &str, needle: &str) -> Option<Range<usize>> {
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }

    let needle_folded = needle.to_lowercase();
    let needle_len = needle.chars().count();
    text.char_indices().find_map(|(start, _)| {
        let end = text
            .get(start..)?
            .char_indices()
            .nth(needle_len)
            .map_or(text.len(), |(offset, _)| start.saturating_add(offset));
        let candidate = text.get(start..end)?;
        (candidate.to_lowercase() == needle_folded).then_some(start..end)
    })
}

fn wiki_link_at(text: &Rope, offset: usize) -> Option<WikiLink> {
    if offset > text.len() || !text.is_char_boundary(offset) {
        return None;
    }

    let position = text.offset_to_position(offset);
    let line = usize::try_from(position.line).ok()?;
    let line_start = text.line_start_offset(line);
    let before = text.slice(line_start..offset).to_string();
    let open_index = before.rfind("[[")?;
    let query = before.get(open_index.saturating_add(2)..)?;

    // A closed link or a link that already points at an anchor or label is not being edited any more.
    if query.contains("]]") || query.contains(['|', '#']) {
        return None;
    }

    let replace_start = line_start.checked_add(open_index)?;
    let after = text
        .slice(offset..text.len().min(offset.saturating_add(2)))
        .to_string();
    let replace_end = if after == "]]" {
        offset.saturating_add(2)
    } else {
        offset
    };

    Some(WikiLink {
        query: query.trim().to_string(),
        replace_start,
        replace_end,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;
    use datalith_core::file_types::RegisteredFileTypes;

    struct TempVault(PathBuf);

    impl TempVault {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .join(format!("datalith-wikilink-{:032x}", rand::random::<u128>()));
            std::fs::create_dir_all(&root).unwrap();
            for name in ["Source.md", "Alpha.md", "Alpine.md", "Beta.md"] {
                std::fs::write(root.join(name), "").unwrap();
            }
            Self(root)
        }
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn markdown_file_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".to_string(),
            datalith_core::file_types::FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    fn catalog_for(root: &Path) -> VaultCatalog {
        let catalog = VaultCatalog::open(root, markdown_file_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));
        catalog
    }

    #[test]
    fn catalog_suggestions_filter_sort_and_qualify_duplicates() {
        let vault = TempVault::new();
        for relative in ["alpha/Note.md", "beta/nested/Note.md", "beta/Other.md"] {
            let path = vault.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let source = vault.0.join("Source.md");
        let catalog = catalog_for(&vault.0);

        let suggestions = catalog.suggest_wiki_links("note", Some(&source), MAX_SUGGESTIONS);
        let rows = suggestions
            .iter()
            .map(|suggestion| {
                (
                    suggestion.label.as_str(),
                    suggestion.detail.as_deref(),
                    suggestion.path.as_str(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                ("Note", Some("alpha"), "alpha/Note.md"),
                ("Note", Some("beta/nested"), "beta/nested/Note.md"),
            ]
        );

        let suggestions = catalog.suggest_wiki_links("oth", Some(&source), MAX_SUGGESTIONS);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].label, "Other");
        assert_eq!(suggestions[0].detail.as_deref(), Some("beta"));
        assert_eq!(suggestions[0].path, "beta/Other.md");

        let suggestions = catalog.suggest_wiki_links("alpha/", Some(&source), MAX_SUGGESTIONS);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].path, "alpha/Note.md");

        let suggestions = catalog.suggest_wiki_links("sour", Some(&source), MAX_SUGGESTIONS);
        assert_eq!(suggestions, Vec::new());
    }

    #[test]
    fn resolves_minimal_targets_when_accepting_suggestions() {
        let vault = TempVault::new();
        for relative in ["alpha/Note.md", "beta/nested/Note.md", "beta/Other.md"] {
            let path = vault.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let catalog = catalog_for(&vault.0);

        assert_eq!(catalog.wiki_link_target("beta/Other.md", "Other"), "Other");
        assert_eq!(
            catalog.wiki_link_target("alpha/Note.md", "Note"),
            "alpha/Note"
        );
        assert_eq!(
            catalog.wiki_link_target("beta/nested/Note.md", "Note"),
            "beta/nested/Note"
        );
    }

    #[test]
    fn catalog_suggestions_are_limited() {
        let vault = TempVault::new();
        for index in 0..MAX_SUGGESTIONS.saturating_add(8) {
            std::fs::write(vault.0.join(format!("Match{index:02}.md")), "").unwrap();
        }
        let catalog = catalog_for(&vault.0);

        let suggestions = catalog.suggest_wiki_links("match", None, MAX_SUGGESTIONS);
        assert_eq!(suggestions.len(), MAX_SUGGESTIONS);
    }
}

/// S3M: the desktop's wiki-link rules against their copy in `datalith_core::markdown::edit`,
/// before the desktop switches to it. Every byte offset of every text in the corpus, through
/// the same `Rope` calls the desktop makes.
#[cfg(test)]
mod shared_equivalence {
    use super::*;
    use datalith_core::markdown::edit::wikilink as shared;

    /// The desktop's call into the shared rule: the line up to the caret and the two bytes after
    /// it, read from the rope with the calls `wiki_link_at` makes.
    fn shared_link_at(text: &Rope, offset: usize) -> Option<WikiLink> {
        if offset > text.len() || !text.is_char_boundary(offset) {
            return None;
        }
        let row = usize::try_from(text.offset_to_position(offset).line).ok()?;
        let line_start = text.line_start_offset(row);
        let mut window = text.slice(line_start..offset).to_string();
        let caret = window.len();
        // Two bytes, or fewer when they would split a character: the old read panicked there.
        let mut after_end = text.len().min(offset.saturating_add(2));
        while !text.is_char_boundary(after_end) {
            after_end = after_end.saturating_sub(1);
        }
        window.push_str(&text.slice(offset..after_end).to_string());
        let link = shared::wiki_link_at(&window, caret)?;
        Some(WikiLink {
            query: link.query,
            replace_start: line_start.checked_add(link.range.start)?,
            replace_end: line_start.checked_add(link.range.end)?,
        })
    }

    pub(super) const CORPUS: &[&str] = &[
        "",
        "plain text",
        "[[",
        "[[]]",
        "see [[Alp",
        "see [[Alp]] and more",
        "[[a]] then [[Beta",
        "[[a|label",
        "[[a#heading",
        "[[  spaced  ]]",
        "first\nsecond [[Note\nthird [[x]]",
        "crlf\r\n[[Win\r\ndows]]",
        "[[é🦀 note]]",
        "日本語 [[日本語のノート]] 後",
        "[[a/b/Note",
        "[[[[nested",
        "]][[after",
        "[[x]",
        "[[x]]]]",
        "\n\n[[\n",
        "tab\t[[Tab\tbed",
        "🦀[[🦀🦀]]🦀",
    ];

    #[test]
    fn wiki_link_at_matches_the_shared_rule_at_every_offset() {
        let mut compared = 0usize;
        let mut panicked = 0usize;
        for text in CORPUS {
            let rope = Rope::from(*text);
            for offset in 0..=text.len().saturating_add(2) {
                let new = shared_link_at(&rope, offset);
                let Ok(old) = std::panic::catch_unwind(|| wiki_link_at(&rope, offset)) else {
                    // The old rule read two bytes past the caret and panicked when they split a
                    // character; the shared one finds the same open link, not closed by `]]`.
                    let new = new.expect("an open link");
                    assert_eq!(new.replace_end, offset, "{text:?} at {offset}");
                    panicked = panicked.saturating_add(1);
                    continue;
                };
                assert_eq!(
                    old.as_ref()
                        .map(|link| (&link.query, link.replace_start, link.replace_end)),
                    new.as_ref()
                        .map(|link| (&link.query, link.replace_start, link.replace_end)),
                    "{text:?} at {offset}"
                );
                compared = compared.saturating_add(1);
            }
        }
        assert!(compared > 300, "{compared}");
        // `[[é🦀 note]]`, `日本語 [[日本語のノート]] 後` and `🦀[[🦀🦀]]🦀` reach the old panic.
        assert!(panicked > 0, "{panicked}");
        eprintln!("wiki_link_at: {compared} offsets equal, {panicked} where the old rule panicked");
    }

    #[test]
    fn query_parts_and_highlights_match_the_shared_rule() {
        let queries = [
            "",
            "Note",
            "a/b/Note",
            "/",
            "a/",
            "/b",
            " sp ",
            "Ünï",
            "日本",
            "🦀/🦀",
        ];
        let labels = [
            "Note",
            "Ünïcode Note",
            "日本語のノート",
            "🦀 crab",
            "",
            "a/b",
        ];
        for query in queries {
            assert_eq!(query_parts(query), shared::query_parts(query), "{query:?}");
            for label in labels {
                assert_eq!(
                    highlight_in(label, query),
                    shared::highlight_in(label, query),
                    "{label:?} {query:?}"
                );
            }
        }
        assert_eq!(MIN_QUERY_CHARS, shared::MIN_QUERY_CHARS);
        assert_eq!(MAX_SUGGESTIONS, shared::MAX_SUGGESTIONS);
        assert_eq!(SUGGESTION_DEBOUNCE, shared::SUGGESTION_DEBOUNCE);
    }
}
