use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use datalith_ui::fonts::ResolvedFonts;
use datalith_vault::source;
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, h_flex, input::Input, list::ListItem, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, HighlightStyle, StyledText, div, px};

use super::workspace::{Workspace, name};

/// How far a revealed row stays from the edges of the list, in points.
const MARGIN: f32 = 8.;
/// Indentation per level of the tree, in points.
const INDENT: f32 = 16.;
/// The least height of a row: Apple's 44 pt, Material's 48 dp. Rows grow
/// with the text.
#[cfg(target_os = "ios")]
const ROW_HEIGHT: f32 = 44.;
#[cfg(not(target_os = "ios"))]
const ROW_HEIGHT: f32 = 48.;

/// The vault as a tree: the root's entries, and those of every folder
/// opened under it. A folder stays open until it is closed, across
/// launches; the open document's folders open with it.
pub struct Folder {
    pub path: PathBuf,
    expanded: BTreeSet<PathBuf>,
    /// The entries of the root and of each open folder.
    entries: BTreeMap<PathBuf, Vec<(PathBuf, bool)>>,
    scroll: gpui_kit::ScrollHandle,
    /// A folder opening (true) or closing, and since when. A closing folder
    /// keeps its rows until they have folded away.
    motion: Option<(PathBuf, bool, Instant)>,
    /// A row to bring fully into view once the tree is laid out with it, and
    /// how many frames have been drawn since it was asked for.
    reveal: RefCell<Option<(PathBuf, u8)>>,
}

/// The visible entries of `dir`, folders first, each sorted by name.
fn list(dir: &Path) -> std::io::Result<Vec<(PathBuf, bool)>> {
    let mut files = Vec::new();
    let filesystem = !source::is_read_only(dir) && !source::is_provider(dir);
    for (path, directory) in source::read_dir_with_types(dir)? {
        if !name(&path).starts_with('.') && (!filesystem || !path.is_symlink()) {
            files.push((path, directory));
        }
    }
    files.sort_by_cached_key(|(path, dir)| (!dir, name(path).to_lowercase()));
    Ok(files)
}

/// One row of the tree: its path, whether it is a folder, and its depth.
pub type Entry<'a> = (&'a Path, bool, u16);

/// The rows of a tree, depth first, without recursion: the main thread of
/// an iPhone has a small stack.
fn flatten<'a>(
    root: &Path,
    entries: &'a BTreeMap<PathBuf, Vec<(PathBuf, bool)>>,
    expanded: &BTreeSet<PathBuf>,
) -> Vec<Entry<'a>> {
    let mut rows = Vec::new();
    let mut stack: Vec<Entry<'a>> = Vec::new();
    let push = |stack: &mut Vec<Entry<'a>>, dir: &Path, depth: u16| {
        if let Some(children) = entries.get(dir) {
            stack.extend(children.iter().rev().map(|(p, d)| (p.as_path(), *d, depth)));
        }
    };
    push(&mut stack, root, 0);
    while let Some(entry @ (path, folder, depth)) = stack.pop() {
        rows.push(entry);
        if folder && expanded.contains(path) {
            push(&mut stack, path, depth.saturating_add(1));
        }
    }
    rows
}

impl Folder {
    pub fn new(path: PathBuf) -> std::io::Result<Self> {
        let mut folder = Self {
            path,
            expanded: BTreeSet::new(),
            entries: BTreeMap::new(),
            scroll: gpui_kit::ScrollHandle::new(),
            motion: None,
            reveal: RefCell::new(None),
        };
        folder.reload()?;
        Ok(folder)
    }

    /// Reads the root and the open folders again. A folder that vanished,
    /// deleted or moved, closes.
    pub fn reload(&mut self) -> std::io::Result<()> {
        self.entries.clear();
        self.entries.insert(self.path.clone(), list(&self.path)?);
        let open: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        for dir in open {
            match list(&dir) {
                Ok(files) if source::is_dir(&dir) => {
                    self.entries.insert(dir, files);
                }
                _ => {
                    self.expanded.remove(&dir);
                }
            }
        }
        Ok(())
    }

    /// The rows the tree shows, in order.
    pub(crate) fn visible(&self) -> Vec<Entry<'_>> {
        flatten(&self.path, &self.entries, &self.expanded)
    }

    pub(crate) fn is_expanded(&self, dir: &Path) -> bool {
        self.expanded.contains(dir)
    }

    /// Opens or closes `dir`. With `animate`, its rows unfold, or fold
    /// away: then it returns true, and [`Self::finish_closing`] closes it
    /// once they have.
    pub(crate) fn toggle(&mut self, dir: &Path, animate: bool) -> std::io::Result<bool> {
        if self.expanded.contains(dir) {
            if animate {
                self.motion = Some((dir.to_owned(), false, Instant::now()));
                return Ok(true);
            }
            self.close_dir(dir);
            return Ok(false);
        }
        self.open_dir(dir)?;
        self.motion = animate.then(|| (dir.to_owned(), true, Instant::now()));
        Ok(false)
    }

    fn close_dir(&mut self, dir: &Path) {
        self.expanded.remove(dir);
        self.entries.remove(dir);
        if self.motion.as_ref().is_some_and(|(d, ..)| d == dir) {
            self.motion = None;
        }
    }

    /// The rows of `dir` have folded away: it closes.
    pub(crate) fn finish_closing(&mut self, dir: &Path) {
        if self
            .motion
            .as_ref()
            .is_some_and(|(d, opening, _)| d == dir && !opening)
        {
            self.close_dir(dir);
        }
    }

    /// Whether a folder is still opening or closing.
    pub(crate) fn moving(&self) -> bool {
        self.motion
            .as_ref()
            .is_some_and(|(.., since)| since.elapsed() < datalith_ui::motion::EXPAND)
    }

    /// The folder in motion and how much of its rows show, from 0 to 1.
    fn unfolding(&self, reduce: bool) -> Option<(&Path, f32)> {
        let (dir, opening, since) = self.motion.as_ref()?;
        let t = datalith_ui::motion::progress(since.elapsed(), datalith_ui::motion::EXPAND, reduce);
        let shown = if *opening {
            datalith_ui::motion::ease_out(t)
        } else {
            1. - datalith_ui::motion::ease_out(t)
        };
        (t < 1.).then_some((dir.as_path(), shown))
    }

    /// How far a folder's chevron has turned toward open, from 0 to 1.
    fn turned(&self, dir: &Path, reduce: bool) -> f32 {
        match self.unfolding(reduce) {
            Some((moving, shown)) if moving == dir => shown,
            _ => f32::from(u8::from(self.expanded.contains(dir))),
        }
    }

    fn open_dir(&mut self, dir: &Path) -> std::io::Result<()> {
        if dir == self.path || !dir.starts_with(&self.path) {
            return Ok(());
        }
        let files = list(dir)?;
        self.entries.insert(dir.to_owned(), files);
        self.expanded.insert(dir.to_owned());
        Ok(())
    }

    /// Opens the folders that hold `path`, and `path` itself when it is a
    /// folder, so its row is on screen.
    pub(crate) fn expand_to(&mut self, path: &Path) {
        let mut dirs: Vec<&Path> = path
            .ancestors()
            .skip(usize::from(!source::is_dir(path)))
            .take_while(|p| *p != self.path && p.starts_with(&self.path))
            .collect();
        dirs.reverse();
        for dir in dirs {
            if !self.expanded.contains(dir) && self.open_dir(dir).is_err() {
                break;
            }
        }
    }

    /// Whether a row waits to be revealed: frames must keep coming while
    /// the tree is on screen, for the one that has it laid out.
    pub(crate) fn revealing(&self) -> bool {
        self.reveal.borrow().is_some()
    }

    /// Brings the row of `path` fully into view, centred, once the tree has
    /// been laid out with it.
    pub(crate) fn reveal(&self, path: &Path) {
        *self.reveal.borrow_mut() = Some((path.to_owned(), 0));
    }

    /// Scrolls to the row waiting to be revealed, from the layout of the
    /// last frame, once that frame had the row.
    fn apply_reveal(&self, visible: &[Entry<'_>]) {
        let mut slot = self.reveal.borrow_mut();
        let Some((path, frames)) = slot.as_mut() else {
            return;
        };
        let Some(ix) = visible.iter().position(|(p, ..)| *p == path.as_path()) else {
            *slot = None;
            return;
        };
        let laid_out = *frames > 0
            && self
                .scroll
                .bounds_for_item(visible.len().saturating_sub(1))
                .is_some()
            && self.scroll.bounds_for_item(visible.len()).is_none();
        let Some(item) = self.scroll.bounds_for_item(ix).filter(|_| laid_out) else {
            *frames = frames.saturating_add(1);
            if *frames > 30 {
                *slot = None;
            }
            return;
        };
        *slot = None;
        let view = self.scroll.bounds();
        let height = f32::from(view.size.height);
        let top = f32::from(item.top()) - f32::from(view.top());
        let size = f32::from(item.size.height);
        let shown = -f32::from(self.scroll.offset().y);
        if top >= shown + MARGIN && top + size <= shown + height - MARGIN {
            return;
        }
        let max = f32::from(self.scroll.max_offset().y).max(0.);
        let target = (top - (height - size) / 2.).clamp(0., max);
        self.scroll.set_offset(gpui_kit::point(px(0.), px(-target)));
    }

    /// A renamed or moved folder stays open, with the folders inside it.
    pub(crate) fn renamed(&mut self, old: &Path, new: &Path) {
        let moved: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|p| p.starts_with(old))
            .cloned()
            .collect();
        for dir in moved {
            self.expanded.remove(&dir);
            if let Ok(rest) = dir.strip_prefix(old) {
                self.expanded.insert(new.join(rest));
            }
        }
    }

    /// The open folders, relative to the root, for the session.
    pub(crate) fn expanded(&self) -> Vec<PathBuf> {
        self.expanded
            .iter()
            .filter_map(|p| p.strip_prefix(&self.path).ok().map(Path::to_owned))
            .collect()
    }

    /// Opens the folders a session remembers, relative to the root.
    pub(crate) fn restore_expanded(&mut self, relative: &[PathBuf]) {
        for dir in relative {
            let dir = self.path.join(dir);
            if source::is_dir(&dir) && !dir.is_symlink() {
                let _ = self.open_dir(&dir);
            }
        }
    }

    pub(super) fn scroll_y(&self) -> f32 {
        self.scroll.offset().y.into()
    }
    pub(super) fn restore(&self, y: f32) {
        self.scroll.set_offset(gpui_kit::point(px(0.), px(y)));
    }

    /// One file or folder row; the path is its identity. A touch opens a
    /// file or opens and closes a folder; a long press lifts the row and
    /// opens its sheet, the one way to act on it: no button on every row
    /// repeats that sheet.
    ///
    /// The row shows a finger on it at once, before GPUI knows the touch is
    /// a tap, and fades when the finger lifts. `depth` indents a row of the
    /// tree under its folder, with a guide line per level.
    #[expect(clippy::too_many_arguments, reason = "one row, many facts")]
    #[expect(
        clippy::too_many_lines,
        reason = "one row: its parts, states and motion"
    )]
    fn row(
        &self,
        workspace: &Workspace,
        path: &Path,
        folder: bool,
        depth: u16,
        detail: Option<AnyElement>,
        selected: Option<&Path>,
        cx: &Context<Workspace>,
    ) -> impl IntoElement + use<> {
        let reduce = crate::workspace::reduce_motion(cx);
        let (stem, extension) = if folder {
            (name(path), None)
        } else {
            label_parts(path)
        };
        let label = extension
            .as_ref()
            .map_or_else(|| stem.clone(), |ext| format!("{stem}{ext}"));
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        // At accessibility text sizes the name wraps rather than truncates.
        let large = datalith_ui::touch::accessibility_text(cx);
        let glyph = if large { 24. } else { 16. };
        // A folder has a chevron, which turns as it opens, then the pixel
        // folder of the desktop's tree, open or closed. A file keeps the
        // chevron's place, so names line up, then its type's icon.
        let open = folder && self.is_expanded(path);
        let chevron = folder.then(|| {
            let turn = self.turned(path, reduce);
            Icon::new(IconName::ChevronRight)
                .size(px(glyph))
                .text_color(muted)
                .rotate(gpui_kit::radians(turn * std::f32::consts::FRAC_PI_2))
        });
        let icon = if folder {
            Icon::new(if open {
                IconName::FolderOpen
            } else {
                IconName::Folder
            })
        } else {
            Icon::new(workspace.registry.config_for(Some(path)).icon)
        };
        let chevron = div()
            .flex_none()
            .w(px(glyph))
            .flex()
            .items_center()
            .children(chevron);
        // The open document, or the row whose sheet is open.
        let lifted = workspace.menu_target() == Some(path);
        let active = Some(path) == selected || lifted;
        // The kind is in the icon: an extension stays, quiet, for two files
        // that share a name.
        let name_text = match extension {
            Some(_) => StyledText::new(label.clone())
                .with_highlights([(
                    stem.len()..label.len(),
                    HighlightStyle {
                        color: Some(muted),
                        ..Default::default()
                    },
                )])
                .into_any_element(),
            None => stem.into_any_element(),
        };
        let text = v_flex()
            .flex_1()
            .min_w_0()
            .when(detail.is_some(), gpui_kit::Styled::py_1)
            .child(
                div()
                    .when(!large, gpui_kit::Styled::truncate)
                    .when(large, gpui_kit::Styled::whitespace_normal)
                    .child(name_text),
            )
            .children(detail);
        let target = path.to_owned();
        let view = cx.entity().downgrade();
        let pressed = path.to_owned();
        let touch = datalith_ui::touch::touch_down_area(move |_, cx| {
            let _ = view.update(cx, |s, cx| s.press_row(pressed.clone(), cx));
        });
        let view = cx.entity().downgrade();
        let menu = path.to_owned();
        let press = datalith_ui::touch::long_press_area(move |_, w, cx| {
            let _ = view.update(cx, |s, cx| s.show_file_actions(&menu, folder, w, cx));
        });
        let id = gpui_kit::SharedString::from(format!("entry:{}", path.display()));
        let accessibility = if folder {
            format!("{label}, folder, {}", if open { "open" } else { "closed" })
        } else {
            label
        };
        // One guide per level, under the chevron of each enclosing folder:
        // the rows of a folder hang from it.
        let guides = (0..depth).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(f32::from(level).mul_add(INDENT, 8. + glyph / 2.)))
                .w(px(1.))
                .bg(theme.border)
        });
        let inset = f32::from(depth).mul_add(INDENT, 8.);
        // Pressed, flashed or selected, over the sidebar's own surface.
        let surface = theme.background;
        let mut fill = if active { theme.selection } else { surface };
        let flash = workspace.flashing(path, reduce);
        if flash > 0. {
            fill = fill.blend(theme.selection.opacity(flash));
        }
        let pressed = workspace.pressed(path, reduce);
        if pressed > 0. {
            fill = fill.blend(theme.foreground.opacity(0.1 * pressed));
        }
        let shaded = active || flash > 0. || pressed > 0.;
        let row = div()
            .relative()
            .w_full()
            .child(
                ListItem::new(id)
                    .w_full()
                    .accessibility_label(accessibility)
                    .min_h(px(ROW_HEIGHT))
                    .pl(px(inset))
                    .pr(px(8.))
                    .when(shaded, |row| row.bg(fill))
                    .child(
                        h_flex()
                            .w_full()
                            .child(chevron.mr(px(4.)))
                            .child(icon.size(px(glyph)).flex_none().mr(px(8.)))
                            .child(text),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.release_row(cx);
                        // Held past a long press while the main thread was
                        // busy, so GPUI's timer came after the lift: still
                        // the long press, never an open.
                        if crate::commands::held_as_long_press() {
                            v.show_file_actions(&target, folder, w, cx);
                        } else if folder {
                            v.toggle_folder(&target, cx);
                        } else {
                            v.open_from_sidebar(target.clone(), w, cx);
                        }
                    })),
            )
            .children(guides)
            .child(touch)
            .child(press);
        if !lifted {
            return row.into_any_element();
        }
        // Lifted while its sheet is up: a little larger, on a shadow.
        let lift = move |el: gpui_kit::Div, t: f32| {
            el.mx(px(-4. * t))
                .rounded(px(8. * t))
                .shadow(vec![gpui_kit::BoxShadow {
                    color: gpui_kit::black().opacity(0.22 * t),
                    offset: gpui_kit::point(px(0.), px(3. * t)),
                    blur_radius: px(10. * t),
                    spread_radius: px(0.),
                    inset: false,
                }])
        };
        if reduce {
            return lift(row, 1.).into_any_element();
        }
        gpui_kit::AnimationExt::with_animation(
            row,
            ("lift", workspace.sheet_serial()),
            datalith_ui::motion::appear(),
            lift,
        )
        .into_any_element()
    }

    fn subtitle(text: String, cx: &Context<Workspace>) -> AnyElement {
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .child(text)
            .into_any_element()
    }

    fn section(title: &'static str, cx: &Context<Workspace>) -> impl IntoElement + use<> {
        div()
            .px_2()
            .pt_3()
            .pb_1()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(title)
    }

    /// What an empty vault says, in the middle of the space the rows leave.
    fn empty_folder(cx: &Context<Workspace>) -> impl IntoElement + use<> {
        div()
            .px(px(8.))
            .py(px(12.))
            .text_color(cx.theme().muted_foreground)
            .child("No files")
    }

    /// Wraps the rows of a folder opening or closing, `shown` of the way:
    /// they unfold to their height as they fade in. The height is an
    /// estimate, as a row is at least its touch height and grows with the
    /// text; once open the rows take their own height.
    fn unfolding_group(rows: Vec<AnyElement>, shown: f32, cx: &Context<Workspace>) -> AnyElement {
        let line = f32::from(cx.theme().font_size) * 2.;
        let estimate =
            ROW_HEIGHT.max(line) * f32::from(u16::try_from(rows.len()).unwrap_or(u16::MAX));
        // Never shrunk by the list around it: clipped, its least height
        // would otherwise be nothing in a tree taller than the screen.
        v_flex()
            .flex_none()
            .w_full()
            .overflow_hidden()
            .max_h(px(estimate * shown))
            .opacity(shown)
            .children(rows)
            .into_any_element()
    }

    fn rows(
        &self,
        workspace: &Workspace,
        selected: Option<&Path>,
        cx: &Context<Workspace>,
    ) -> impl IntoElement + use<> {
        let mut rows = v_flex()
            .id("files")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            // A swipe sideways opens or closes the drawer: it never scrolls.
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            // Spacing in points, not rems: at accessibility text sizes the
            // names keep the width of the drawer and wrap between words.
            .p(px(8.));
        let search = &workspace.search;
        // A phone lists what search finds on its own screen: the tree stays
        // a tree, even under a query left from before.
        let query = if workspace.pulls_search() {
            String::new()
        } else {
            search.query(cx)
        };
        let query = query.trim();
        if query.is_empty() {
            if !workspace.pulls_search() && search.focused && !search.recent.is_empty() {
                rows = rows.child(Self::section("Recent", cx));
                for path in &search.recent {
                    let parent = workspace.parent_label(path).map(|p| Self::subtitle(p, cx));
                    rows = rows.child(self.row(workspace, path, false, 0, parent, selected, cx));
                }
                return rows;
            }
            // Built one row at a time: the stack of an iPhone's main thread
            // is small.
            let visible = self.visible();
            let reduce = crate::workspace::reduce_motion(cx);
            let unfolding = self.unfolding(reduce);
            if unfolding.is_none() {
                self.apply_reveal(&visible);
            }
            let mut group: Vec<AnyElement> = Vec::new();
            for (path, folder, depth) in &visible {
                let row = self
                    .row(workspace, path, *folder, *depth, None, selected, cx)
                    .into_any_element();
                match unfolding {
                    Some((dir, _)) if path.starts_with(dir) && *path != dir => group.push(row),
                    _ => {
                        if let Some((_, shown)) = unfolding.filter(|_| !group.is_empty()) {
                            rows = rows.child(Self::unfolding_group(
                                std::mem::take(&mut group),
                                shown,
                                cx,
                            ));
                        }
                        rows = rows.child(row);
                    }
                }
            }
            if let Some((_, shown)) = unfolding.filter(|_| !group.is_empty()) {
                rows = rows.child(Self::unfolding_group(group, shown, cx));
            }
            if visible.is_empty() {
                rows = rows.child(Self::empty_folder(cx));
            }
            return rows;
        }
        rows.children(workspace.search_rows(query, cx))
    }

    /// The vault's name, which a touch turns into the list of vaults to
    /// switch to; a long press offers to create at the top of the vault. A
    /// lock marks a read-only vault.
    fn header(&self, workspace: &Workspace, cx: &Context<Workspace>) -> impl IntoElement + use<> {
        let read_only = workspace.root.as_deref().is_some_and(source::is_read_only);
        let name = workspace.folder_name(&self.path);
        let large = datalith_ui::touch::accessibility_text(cx);
        let muted = cx.theme().muted_foreground;
        // The size of a row's icon, at every text size.
        let glyph = px(if large { 24. } else { 16. });
        let title = h_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(cx.global::<ResolvedFonts>().headings.clone())
                    .map(|el| {
                        // The pixel font is wide: at accessibility sizes a
                        // smaller step keeps a vault's name in whole words.
                        if large {
                            el.whitespace_normal().line_clamp(3).text_sm()
                        } else {
                            el.truncate().text_xl()
                        }
                    })
                    .child(name.clone()),
            )
            .when(read_only, |el| {
                el.child(
                    Icon::new(datalith_ui::icons::DatalithIcon::Lock)
                        .size(glyph)
                        .text_color(muted),
                )
            })
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(glyph)
                    .text_color(muted),
            );
        let press = (!read_only).then(|| {
            let view = cx.entity().downgrade();
            datalith_ui::touch::long_press_area(move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.show_root_actions(w, cx));
            })
        });
        let label = if read_only {
            format!("{name}, read only, switch vault")
        } else {
            format!("{name}, switch vault")
        };
        // Spacing in points, as the rows': the name keeps the width.
        div().relative().px(px(8.)).child(
            div()
                .relative()
                .child(
                    ListItem::new("vault-switcher")
                        .w_full()
                        .min_h(px(48.))
                        .px(px(8.))
                        .accessibility_label(label)
                        .child(title)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            // A long press the busy main thread took for a tap.
                            if !read_only && crate::commands::held_as_long_press() {
                                s.show_root_actions(w, cx);
                            } else {
                                s.show_vaults(cx);
                            }
                        })),
                )
                .children(press),
        )
    }

    /// A phone has no search field here: search is pulled down from the top,
    /// over the tree as over a document. Elsewhere, with `compact` (the
    /// browser fills the screen, as on a Duo half open) the field sits at
    /// the bottom, within reach of the thumb and right above the keyboard
    /// it raises; beside a document it stays under the header, like a
    /// sidebar's.
    pub fn render(
        &self,
        workspace: &Workspace,
        selected: Option<&Path>,
        compact: bool,
        cx: &Context<Workspace>,
    ) -> impl IntoElement {
        let input = &workspace.search.input;
        // Android draws its bar over the folder, except while the search,
        // which hides that bar, is being typed: what is under the bar keeps
        // clear of it, the last of the tree or the field at its bottom.
        let bar =
            crate::workspace::floating_bar_clearance(cx).filter(|_| !workspace.search.focused);
        let search = div()
            .px_3()
            .py_1()
            .when_some(bar.filter(|_| compact), gpui_kit::Styled::mb)
            .child(
                Input::new(input).cleanable(true).prefix(
                    // The size of a row's icon, at every text size.
                    Icon::new(IconName::Search)
                        .map(|icon| {
                            if datalith_ui::touch::accessibility_text(cx) {
                                icon.size(px(24.))
                            } else {
                                icon.size_4()
                            }
                        })
                        .text_color(cx.theme().muted_foreground),
                ),
            );
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let search = search.child(super::text_input::registration(input));
        // At the top of the tree, a pull down reveals search.
        // A long press on the space under the rows creates at the top of the
        // vault; a row's own long press answers first. A pan lets go of the
        // row a finger landed on.
        let view = cx.entity().downgrade();
        let root_press = datalith_ui::touch::long_press_area(move |_, w, cx| {
            let _ = view.update(cx, |s, cx| s.show_root_actions(w, cx));
        });
        let view = cx.entity().downgrade();
        let panned = gpui_kit::canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &gpui_kit::ScrollEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture
                        && event.touch_phase == gpui_kit::TouchPhase::Started
                    {
                        let _ = view.update(cx, Workspace::release_row);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let rows = v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            // Without the field under them, the rows end above the bar:
            // none scrolls under it.
            .when_some(
                bar.filter(|_| !compact || workspace.pulls_search()),
                gpui_kit::Styled::mb,
            )
            .child(root_press)
            .child(panned)
            .child(self.rows(workspace, selected, cx))
            .child(datalith_ui::gesture::scroll_region(
                &self.scroll,
                gpui_kit::Axis::Vertical,
            ));
        let panel = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.header(workspace, cx));
        // A phone pulls search down from the top: one field, not two.
        if workspace.pulls_search() {
            return panel.child(rows);
        }
        if compact {
            panel.child(rows).child(search)
        } else {
            panel.child(search).child(rows)
        }
    }
}

/// A file's name as a row shows it: a note without `.md`, any other file
/// with its extension apart, to be set quietly.
fn label_parts(path: &Path) -> (String, Option<String>) {
    let title = super::workspace::title(path);
    match title.rfind('.') {
        Some(dot) if dot > 0 && title == name(path) => {
            let (stem, ext) = title.split_at(dot);
            (stem.to_owned(), Some(ext.to_owned()))
        }
        _ => (title, None),
    }
}

#[cfg(test)]
mod tests {
    use super::{Folder, label_parts};
    use std::path::Path;

    fn vault() -> anyhow::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        for d in ["Projects/Old", "Areas", ".hidden"] {
            std::fs::create_dir_all(dir.path().join(d))?;
        }
        for f in [
            "Projects/Plan.md",
            "Projects/Old/Notes.md",
            "Inbox.md",
            "areas.md",
        ] {
            std::fs::write(dir.path().join(f), "")?;
        }
        Ok(dir)
    }

    fn names(tree: &Folder) -> Vec<(String, u16)> {
        tree.visible()
            .iter()
            .map(|(p, _, depth)| (super::name(p), *depth))
            .collect()
    }

    #[test]
    fn the_tree_lists_folders_first_and_opens_folders_in_place() -> anyhow::Result<()> {
        let dir = vault()?;
        let root = dir.path().to_owned();
        let mut tree = Folder::new(root.clone())?;
        let top = |n: &str| (n.to_owned(), 0);
        anyhow::ensure!(
            names(&tree)
                == [
                    top("Areas"),
                    top("Projects"),
                    top("areas.md"),
                    top("Inbox.md")
                ]
        );
        tree.toggle(&root.join("Projects"), false)?;
        anyhow::ensure!(
            names(&tree)
                == [
                    top("Areas"),
                    top("Projects"),
                    ("Old".into(), 1),
                    ("Plan.md".into(), 1),
                    top("areas.md"),
                    top("Inbox.md")
                ]
        );
        tree.toggle(&root.join("Projects"), false)?;
        anyhow::ensure!(names(&tree).len() == 4);
        Ok(())
    }

    #[test]
    fn a_closing_folder_keeps_its_rows_until_they_have_folded_away() -> anyhow::Result<()> {
        let dir = vault()?;
        let root = dir.path().to_owned();
        let projects = root.join("Projects");
        let mut tree = Folder::new(root)?;
        anyhow::ensure!(!tree.toggle(&projects, true)?, "opening needs no finish");
        anyhow::ensure!(tree.moving() && names(&tree).len() == 6);
        anyhow::ensure!(tree.toggle(&projects, true)?, "closing finishes later");
        anyhow::ensure!(names(&tree).len() == 6, "the rows stay while they fold");
        tree.finish_closing(&projects);
        anyhow::ensure!(names(&tree).len() == 4 && !tree.is_expanded(&projects));
        // A finish for a folder no longer closing does nothing.
        tree.toggle(&projects, false)?;
        tree.finish_closing(&projects);
        anyhow::ensure!(tree.is_expanded(&projects));
        Ok(())
    }

    #[test]
    fn a_document_opens_its_folders_and_a_rename_keeps_them_open() -> anyhow::Result<()> {
        let dir = vault()?;
        let root = dir.path().to_owned();
        let mut tree = Folder::new(root.clone())?;
        tree.expand_to(&root.join("Projects/Old/Notes.md"));
        anyhow::ensure!(tree.is_expanded(&root.join("Projects")));
        anyhow::ensure!(tree.is_expanded(&root.join("Projects/Old")));
        anyhow::ensure!(names(&tree).contains(&("Notes.md".into(), 2)));
        anyhow::ensure!(tree.expanded() == [Path::new("Projects"), Path::new("Projects/Old")]);
        std::fs::rename(root.join("Projects"), root.join("Work"))?;
        tree.renamed(&root.join("Projects"), &root.join("Work"));
        tree.reload()?;
        anyhow::ensure!(tree.is_expanded(&root.join("Work/Old")));
        // A folder that vanished closes.
        std::fs::remove_dir_all(root.join("Work/Old"))?;
        tree.reload()?;
        anyhow::ensure!(tree.expanded() == [Path::new("Work")]);
        // A session reopens what it remembers, and nothing outside.
        let mut fresh = Folder::new(root)?;
        fresh.restore_expanded(&["Work".into(), "../elsewhere".into(), "Missing".into()]);
        anyhow::ensure!(fresh.expanded() == [Path::new("Work")]);
        Ok(())
    }

    #[test]
    fn a_row_sets_the_extension_apart_except_for_notes() {
        let parts = |p: &str| label_parts(Path::new(p));
        assert_eq!(parts("v/Basics.md"), ("Basics".into(), None));
        assert_eq!(
            parts("v/Overview.base"),
            ("Overview".into(), Some(".base".into()))
        );
        assert_eq!(
            parts("v/archive.tar.gz"),
            ("archive.tar".into(), Some(".gz".into()))
        );
        assert_eq!(parts("v/LICENSE"), ("LICENSE".into(), None));
        assert_eq!(parts("v/.md"), (".md".into(), None));
    }
}
