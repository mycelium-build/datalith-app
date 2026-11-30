use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use datalith_ui::fonts::ResolvedFonts;
use datalith_vault::source;
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, h_flex, input::Input, list::ListItem, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, HighlightStyle, StyledText, div, px};

use super::workspace::{Workspace, name};

/// The vault as a tree: the root's entries, and those of every folder
/// opened under it. A folder stays open until it is closed, across
/// launches; the open document's folders open with it.
pub struct Folder {
    pub path: PathBuf,
    expanded: BTreeSet<PathBuf>,
    /// The entries of the root and of each open folder.
    entries: BTreeMap<PathBuf, Vec<(PathBuf, bool)>>,
    scroll: gpui_kit::ScrollHandle,
}

/// The visible entries of `dir`, folders first, each sorted by name.
fn list(dir: &Path) -> std::io::Result<Vec<(PathBuf, bool)>> {
    let mut files = Vec::new();
    for path in source::read_dir(dir)? {
        if !name(&path).starts_with('.') && (source::is_read_only(&path) || !path.is_symlink()) {
            files.push((path.clone(), source::is_dir(&path)));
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

    /// Opens or closes `dir`.
    pub(crate) fn toggle(&mut self, dir: &Path) -> std::io::Result<()> {
        if self.expanded.remove(dir) {
            self.entries.remove(dir);
            return Ok(());
        }
        self.open_dir(dir)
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

    /// Scrolls the row of `path` into view, once the tree is laid out.
    pub(crate) fn scroll_to(&self, path: &Path) {
        if let Some(ix) = self.visible().iter().position(|(p, ..)| *p == path) {
            self.scroll.scroll_to_item(ix);
        }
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
    /// file or opens and closes a folder; a long press opens its menu, the
    /// one way to act on it: no button on every row repeats that menu.
    ///
    /// `depth` indents a row of the tree under its folder, with a guide line
    /// per level; `open` is a folder's state in the tree.
    #[expect(clippy::too_many_arguments, reason = "one row, many facts")]
    fn row(
        workspace: &Workspace,
        path: &Path,
        folder: bool,
        depth: u16,
        open: bool,
        detail: Option<AnyElement>,
        selected: Option<&Path>,
        cx: &Context<Workspace>,
    ) -> impl IntoElement + use<> {
        let (stem, extension) = if folder {
            (name(path), None)
        } else {
            label_parts(path)
        };
        let label = extension
            .as_ref()
            .map_or_else(|| stem.clone(), |ext| format!("{stem}{ext}"));
        let muted = cx.theme().muted_foreground;
        // A folder is told by its chevron, which says whether it is open.
        let icon = if folder {
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .text_color(muted)
        } else {
            Icon::new(workspace.registry.config_for(Some(path)).icon)
        };
        // The open document, or the row whose menu is open.
        let active = Some(path) == selected || workspace.menu_target() == Some(path);
        // At accessibility text sizes the name wraps rather than truncates.
        let large = datalith_ui::touch::accessibility_text(cx);
        let glyph = if large { 24. } else { 16. };
        let indent = glyph + 4.;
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
                    .when(large, |el| el.whitespace_normal().line_clamp(3))
                    .child(name_text),
            )
            .children(detail);
        let target = path.to_owned();
        let press = (!source::is_read_only(path)).then(|| {
            let view = cx.entity().downgrade();
            let path = path.to_owned();
            datalith_ui::touch::long_press_area(move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.show_file_actions(&path, folder, w, cx));
            })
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
                .left(px(f32::from(level).mul_add(indent, 8. + glyph / 2.)))
                .w(px(1.))
                .bg(cx.theme().border)
        });
        let inset = f32::from(depth).mul_add(indent, 8.);
        div()
            .relative()
            .w_full()
            .child(
                ListItem::new(id)
                    .w_full()
                    .accessibility_label(accessibility)
                    .min_h(px(44.))
                    .pl(px(inset))
                    .pr(px(8.))
                    .when(active, |row| row.bg(cx.theme().selection))
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(icon.size(px(glyph)))
                            .child(text),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if folder {
                            v.toggle_folder(&target, cx);
                        } else {
                            v.open_from_sidebar(target.clone(), w, cx);
                        }
                    })),
            )
            .children(guides)
            .children(press)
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
        v_flex()
            .flex_1()
            .min_h(px(160.))
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(IconName::FolderOpen).size_6())
            .child("Empty vault")
    }

    /// `clear_bar`: the last row must scroll clear of the bar that floats
    /// over a folder where the host draws none.
    fn rows(
        &self,
        workspace: &Workspace,
        selected: Option<&Path>,
        clear_bar: bool,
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
            .p(px(8.))
            .when(clear_bar, |rows| rows.pb(px(72.)));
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
                    rows = rows.child(Self::row(
                        workspace, path, false, 0, false, parent, selected, cx,
                    ));
                }
                return rows;
            }
            // Built one row at a time: the stack of an iPhone's main thread
            // is small.
            let visible = self.visible();
            for (path, folder, depth) in &visible {
                let open = *folder && self.is_expanded(path);
                rows = rows.child(Self::row(
                    workspace, path, *folder, *depth, open, None, selected, cx,
                ));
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
                Icon::new(IconName::ChevronsUpDown)
                    .size(glyph)
                    .text_color(muted),
            );
        let press = (!read_only).then(|| {
            let view = cx.entity().downgrade();
            let root = self.path.clone();
            datalith_ui::touch::long_press_area(move |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.show_file_actions(&root, true, w, cx));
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
                        .on_click(cx.listener(|s, _, w, cx| s.show_library(w, cx))),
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
        // which hides that bar, is being typed.
        let floating_bar = cfg!(not(target_os = "ios"));
        let search = div()
            .px_3()
            .py_1()
            .when(compact && floating_bar && !workspace.search.focused, |el| {
                el.pb(px(72.))
            })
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
        let rows = v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .child(self.rows(
                workspace,
                selected,
                // Without the field under them on a phone, the rows clear
                // the bar themselves.
                floating_bar && (!compact || workspace.pulls_search()),
                cx,
            ))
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
        tree.toggle(&root.join("Projects"))?;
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
        tree.toggle(&root.join("Projects"))?;
        anyhow::ensure!(names(&tree).len() == 4);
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
