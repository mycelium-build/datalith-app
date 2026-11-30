use super::{Command, Workspace, name};
use datalith_ui::fonts::ResolvedFonts;
use datalith_ui::touch::TouchSize as _;
use datalith_vault::{file_ops, source};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    list::ListItem,
    v_flex,
};
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement, Styled, Window,
    div, prelude::*, px,
};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Create,
    Folder,
    Rename,
    Move,
}
impl Action {
    const fn label(self) -> &'static str {
        match self {
            Self::Create => "New note",
            Self::Folder => "New folder",
            Self::Rename => "Rename",
            Self::Move => "Move",
        }
    }
    const fn title(self) -> &'static str {
        self.label()
    }
    const fn submit(self) -> &'static str {
        match self {
            Self::Create | Self::Folder => "Create",
            Self::Rename => "Rename",
            Self::Move => "Move here",
        }
    }
    fn default_name(self, target: &Path) -> String {
        match self {
            Self::Create => "New Note".into(),
            Self::Folder => "New Folder".into(),
            Self::Rename => name(target),
            Self::Move => String::new(),
        }
    }
}
pub(super) struct FileForm {
    action: Action,
    target: PathBuf,
    directory: PathBuf,
    input: Entity<InputState>,
    /// Where a file can move: every folder of the vault, with its depth.
    directories: Vec<(PathBuf, u16)>,
    error: Option<String>,
    _enter: gpui_kit::Subscription,
}

/// A single, visible file or folder name.
fn validate_name(text: &str) -> Result<(), &'static str> {
    if text.is_empty() {
        return Err("Enter a name");
    }
    if text.starts_with('.') {
        return Err("Names starting with “.” are hidden");
    }
    match Path::new(text).components().collect::<Vec<_>>().as_slice() {
        [Component::Normal(name)] if *name == text => Ok(()),
        _ => Err("Enter a single name without “/”"),
    }
}

/// The part of a name to select for replacement: the stem of a file name.
fn selection_for(name: &str) -> std::ops::Range<usize> {
    let end = Path::new(name)
        .file_stem()
        .filter(|_| Path::new(name).extension().is_some())
        .map_or(name.len(), std::ffi::OsStr::len);
    0..end
}

/// Every folder of the vault where `target` can move, depth first, each with
/// its depth under the root: not `target` itself or a folder inside it, and
/// nothing hidden or linked. Without recursion: an iPhone's main thread has
/// a small stack.
fn destinations(root: &Path, target: &Path) -> Vec<(PathBuf, u16)> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_owned(), 0_u16)];
    while let Some((dir, depth)) = stack.pop() {
        let mut children: Vec<PathBuf> = source::read_dir(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                source::is_dir(p)
                    && !p.is_symlink()
                    && !name(p).starts_with('.')
                    && !p.starts_with(target)
            })
            .collect();
        children.sort_by_cached_key(|p| name(p).to_lowercase());
        stack.extend(
            children
                .into_iter()
                .rev()
                .map(|p| (p, depth.saturating_add(1))),
        );
        found.push((dir, depth));
    }
    found
}

/// "Vault" for the root, otherwise the vault-relative path.
fn location(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => {
            let parts: Vec<_> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            format!("Vault / {}", parts.join(" / "))
        }
        _ => "Vault".into(),
    }
}
/// How long ago, in words: a phone shows the age of a file, and words need
/// no time zone.
fn age(seconds: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let count = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match seconds {
        s if s < MINUTE => "just now".into(),
        s if s < HOUR => count(s / MINUTE, "minute"),
        s if s < DAY => count(s / HOUR, "hour"),
        s if s < 2 * DAY => "yesterday".into(),
        s if s < 30 * DAY => count(s / DAY, "day"),
        s if s < 365 * DAY => count(s / (30 * DAY), "month"),
        s => count(s / (365 * DAY), "year"),
    }
}

/// A file size as people read it.
fn size(bytes: i64) -> String {
    match bytes {
        b if b < 1000 => format!("{b} bytes"),
        b if b < 1_000_000 => format!("{} KB", b.saturating_add(500) / 1000),
        b => {
            let tenths = b.saturating_add(50_000) / 100_000;
            format!("{}.{} MB", tenths / 10, tenths % 10)
        }
    }
}

impl Workspace {
    /// The row whose action sheet is open, which its list keeps highlighted.
    pub(crate) fn menu_target(&self) -> Option<&Path> {
        match &self.choice {
            Some((super::Choice::Actions { target, .. }, _)) => target.as_deref(),
            _ => None,
        }
    }

    /// What the action sheet of a file says under its name: its age and size,
    /// or how many items a folder holds. Nothing for a vault itself.
    pub(super) fn file_detail(&self, path: &Path) -> Option<String> {
        let root = self.root.as_deref()?;
        if !path.starts_with(root) || path == root {
            return None;
        }
        if source::is_dir(path) {
            let count = source::read_dir(path)
                .ok()?
                .iter()
                .filter(|p| !name(p).starts_with('.'))
                .count();
            return Some(match count {
                0 => "Empty folder".into(),
                1 => "1 item".into(),
                n => format!("{n} items"),
            });
        }
        let attributes = source::attributes(path).ok()?;
        let modified = u64::try_from(attributes.modified_ns)
            .ok()
            .filter(|ns| *ns > 0)
            .and_then(|ns| std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_nanos(ns)))
            .and_then(|t| std::time::SystemTime::now().duration_since(t).ok());
        let size = size(attributes.size);
        Some(modified.map_or_else(
            || size.clone(),
            |elapsed| format!("Modified {} · {size}", age(elapsed.as_secs())),
        ))
    }

    /// The native action sheet for one file or folder, from a long press on
    /// its row.
    pub(crate) fn show_file_actions(
        &mut self,
        path: &Path,
        directory: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        // The vault itself is renamed, moved or deleted nowhere here.
        let vault = self.root.as_deref() == Some(path);
        let mut commands = Command::for_file(directory);
        if vault {
            commands.retain(|c| matches!(c, Command::NewNote | Command::NewFolder));
        }
        let choice = super::Choice::Actions {
            title: if vault {
                self.folder_name(path)
            } else {
                name(path)
            },
            target: Some(path.to_owned()),
            commands,
        };
        self.choose(choice, w, cx);
    }

    pub(super) fn perform_file_action(
        &mut self,
        path: PathBuf,
        command: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .root
            .as_ref()
            .is_some_and(|r| path.starts_with(r) && !source::is_read_only(r))
        {
            return;
        }
        match command {
            Command::Rename => self.begin_form(Action::Rename, path, w, cx),
            Command::Move => self.begin_form(Action::Move, path, w, cx),
            Command::Delete => self.remove_file(&path, cx),
            Command::Duplicate => match file_ops::duplicate(&path) {
                Ok(p) => self.changed_files(vec![p], cx),
                Err(e) => {
                    self.message = Some(e.to_string());
                    cx.notify();
                }
            },
            _ => {}
        }
    }

    /// Where a new note or folder goes: the folder whose menu asked for it,
    /// else the open document's folder, else the top of the vault.
    fn creation_folder(&self, target: Option<PathBuf>) -> Option<PathBuf> {
        let root = self.root.clone()?;
        let dir = target
            .filter(|p| source::is_dir(p))
            .or_else(|| {
                self.current()
                    .and_then(|d| d.path.parent().map(Path::to_owned))
            })
            .filter(|p| p.starts_with(&root))
            .unwrap_or(root);
        Some(dir)
    }

    /// Creates a note or a folder: see `creation_folder` for where.
    pub(super) fn begin_creation(
        &mut self,
        folder: bool,
        target: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = if folder {
            Action::Folder
        } else {
            Action::Create
        };
        if let Some(dir) = self.creation_folder(target) {
            self.begin_form(action, dir, w, cx);
        }
    }
    fn begin_form(
        &mut self,
        action: Action,
        target: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if source::is_read_only(&root) || !target.starts_with(&root) {
            return;
        }
        let directory = match action {
            Action::Move | Action::Rename => target.parent().unwrap_or(&root).to_owned(),
            Action::Create | Action::Folder => target.clone(),
        };
        let value = action.default_name(&target);
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(value.clone())
                .placeholder("Name")
        });
        let enter = cx.subscribe_in(&input, w, |s, _, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.submit_file(w, cx);
            }
        });
        self.file_form = Some(FileForm {
            action,
            target,
            directory,
            input: input.clone(),
            directories: Vec::new(),
            error: None,
            _enter: enter,
        });
        self.advance(false);
        if action == Action::Move {
            if let Some(form) = self.file_form.as_mut() {
                form.directories = destinations(&root, &form.target);
            }
        } else {
            // Select the stem so typing replaces the name and keeps ".md".
            let stem = selection_for(&value);
            input.update(cx, |i, cx| i.set_selected_range(stem, cx));
            input.focus_handle(cx).focus(w, cx);
            w.request_virtual_keyboard();
        }
        cx.notify();
    }
    /// Moves the file of the form to `dir`, in one tap.
    fn move_to(&mut self, dir: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = self.file_form.as_mut() {
            form.directory = dir;
        }
        self.submit_file(w, cx);
    }
    pub(super) fn render_form(
        &self,
        form: &FileForm,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut body = v_flex()
            .id("file-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px_3()
            .py_2()
            .gap_2()
            .child(
                div()
                    .font_family(cx.global::<ResolvedFonts>().headings.clone())
                    .text_xl()
                    .child(form.action.title()),
            );
        let root = self.root.clone().unwrap_or_default();
        if form.action == Action::Move {
            body = body.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Move “{}” to", name(&form.target))),
            );
            let current = form.target.parent();
            let large = datalith_ui::touch::accessibility_text(cx);
            let glyph = if large { 24. } else { 16. };
            let indent = glyph + 4.;
            let mut list = v_flex();
            for (ix, (dir, depth)) in form.directories.iter().enumerate() {
                let here = Some(dir.as_path()) == current;
                let label = if *depth == 0 {
                    self.folder_name(dir)
                } else {
                    name(dir)
                };
                let path = dir.clone();
                let inset = f32::from(*depth) * indent;
                let muted = cx.theme().muted_foreground;
                list = list.child(
                    ListItem::new(("move-to", ix))
                        .w_full()
                        .min_h(px(44.))
                        .pl(px(8. + inset))
                        .pr_2()
                        .disabled(here)
                        .accessibility_label(if here {
                            format!("{label}, current folder")
                        } else {
                            label.clone()
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .when(here, |row| row.text_color(muted))
                                .child(Icon::new(IconName::Folder).size(px(glyph)))
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .when(here, |row| row.child(div().text_sm().child("Current"))),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.move_to(path.clone(), w, cx))),
                );
            }
            body = body.child(list);
        } else {
            body = body.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("In {}", location(&root, &form.directory))),
            );
            body = body.child(Input::new(&form.input));
            #[cfg(any(target_os = "ios", target_os = "android"))]
            {
                body = body.child(crate::text_input::registration(&form.input));
            }
        }
        if let Some(error) = &form.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        // Pinned under the fields, so it stays above the keyboard. Back
        // (the bar's, or the system's) cancels; a destination of Move acts
        // in one tap and needs no button.
        let footer = (form.action != Action::Move).then(|| {
            h_flex()
                .px_3()
                .py_2()
                .justify_end()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    Button::new("file-submit")
                        .primary()
                        .touch_h(44.)
                        .label(form.action.submit())
                        .on_click(cx.listener(|s, _, w, cx| s.submit_file(w, cx))),
                )
        });
        v_flex().size_full().child(body).children(footer)
    }

    /// Creates the note `name` (with `.md` unless it has an extension) in the
    /// current folder from a search, then opens it in Edit. An existing file
    /// of that name opens instead.
    pub(crate) fn create_note_named(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.creation_folder(None) else {
            return;
        };
        if let Err(e) = validate_name(name) {
            self.message = Some(e.into());
            cx.notify();
            return;
        }
        let mut path = dir.join(name);
        if path.extension().is_none() {
            path.set_extension("md");
        }
        if !source::exists(&path) {
            if let Err(e) = file_ops::create(&dir, &super::name(&path), "") {
                self.message = Some(e.to_string());
                cx.notify();
                return;
            }
            self.changed_files(vec![path.clone()], cx);
        }
        w.dismiss_virtual_keyboard();
        self.open_from_sidebar(path, w, cx);
        if self
            .current()
            .is_some_and(|d| !d.handler.read(cx).is_editing() && !d.handler.read(cx).is_read_only())
        {
            self.toggle_mode(w, cx);
        }
    }

    fn submit_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.file_form else {
            return;
        };
        let text = form.input.read(cx).value().trim().to_owned();
        if form.action != Action::Move
            && let Err(e) = validate_name(&text)
        {
            form.error = Some(e.into());
            cx.notify();
            return;
        }
        let mut destination = form.directory.join(if form.action == Action::Move {
            name(&form.target)
        } else {
            text
        });
        if form.action == Action::Create && destination.extension().is_none() {
            destination.set_extension("md");
        }
        if destination == form.target {
            self.back(w, cx);
            return;
        }
        if source::exists(&destination) {
            form.error = Some(format!("“{}” already exists here", name(&destination)));
            cx.notify();
            return;
        }
        let old = form.target.clone();
        let action = form.action;
        // A renamed or moved document stays on screen under its new name.
        let reopen = self
            .active
            .as_ref()
            .and_then(|p| p.strip_prefix(&old).ok())
            // `join("")` would add a trailing "/" to a file.
            .map(|rest| {
                if rest.as_os_str().is_empty() {
                    destination.clone()
                } else {
                    destination.join(rest)
                }
            })
            .filter(|_| matches!(action, Action::Rename | Action::Move));
        let result = match action {
            Action::Create => {
                file_ops::create(&form.directory, &name(&destination), "").map(|_| ())
            }
            Action::Folder => source::create_dir(&destination).map_err(Into::into),
            Action::Rename | Action::Move => {
                let Some(c) = &self.catalog else { return };
                file_ops::rename(c, &old, &destination).map(|_| ())
            }
        };
        if let Err(err) = result {
            if let Some(form) = &mut self.file_form {
                form.error = Some(err.to_string());
            }
            cx.notify();
            return;
        }
        if matches!(action, Action::Rename | Action::Move) {
            self.forget_files(&old);
            if let Some(tree) = self.folders.first_mut() {
                tree.renamed(&old, &destination);
                tree.expand_to(&destination);
            }
        } else if let Some(tree) = self.folders.first_mut() {
            // What was created shows in the tree.
            tree.expand_to(&destination);
        }
        self.close_pages();
        self.file_form = None;
        self.message = None;
        w.dismiss_virtual_keyboard();
        self.changed_files(vec![old, destination.clone()], cx);
        if let Some(path) = reopen {
            self.open(path, w, cx);
        }
        if action == Action::Create {
            self.open_from_sidebar(destination, w, cx);
            // A new note is for writing: open it in Edit with the keyboard.
            if self
                .current()
                .is_some_and(|d| !d.handler.read(cx).is_editing())
            {
                self.toggle_mode(w, cx);
            }
        }
    }
    fn forget_files(&mut self, target: &Path) {
        self.documents.retain(|path, _| !path.starts_with(target));
        if self.active.as_ref().is_some_and(|p| p.starts_with(target)) {
            self.active = None;
        }
    }
    pub(super) fn changed_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(c) = &self.catalog {
            c.refresh_paths(paths);
        }
        self.persist_session(cx);
        self.refresh_folder();
        self.search_changed(cx);
        cx.notify();
    }
    pub(super) fn remove_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(root) = &self.root else { return };
        match file_ops::delete(root, path) {
            Ok(deleted) => {
                self.deleted_document = self
                    .current()
                    .filter(|d| d.path.starts_with(path))
                    .map(|d| d.path.clone());
                self.forget_files(path);
                self.deleted = Some(deleted);
                self.changed_files(vec![path.to_owned()], cx);
            }
            Err(err) => {
                self.message = Some(err.to_string());
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_must_be_single_and_visible() {
        assert!(validate_name("Ideas").is_ok());
        assert!(validate_name("Ideas.md").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name(".hidden").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("..").is_err());
    }

    #[test]
    fn renaming_selects_the_stem_only() {
        assert_eq!(selection_for("Welcome.md"), 0..7);
        assert_eq!(selection_for("New Note"), 0..8);
        assert_eq!(selection_for("archive.tar.gz"), 0..11);
    }

    #[test]
    fn a_file_moves_to_any_folder_but_never_into_itself() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for d in ["A/Inner", "B", ".git"] {
            std::fs::create_dir_all(root.join(d))?;
        }
        let found: Vec<(String, u16)> = destinations(root, &root.join("A"))
            .into_iter()
            .map(|(p, depth)| {
                (
                    p.strip_prefix(root).unwrap_or(&p).display().to_string(),
                    depth,
                )
            })
            .collect();
        anyhow::ensure!(found == [(String::new(), 0), ("B".into(), 1)], "{found:?}");
        let all = destinations(root, &root.join("note.md"));
        anyhow::ensure!(all.len() == 4, "{all:?}");
        anyhow::ensure!(
            all.get(2)
                .is_some_and(|(p, depth)| p.ends_with("A/Inner") && *depth == 2)
        );
        Ok(())
    }

    #[test]
    fn locations_read_from_the_vault_root() {
        let root = Path::new("/v");
        assert_eq!(location(root, root), "Vault");
        assert_eq!(location(root, Path::new("/v/a/b")), "Vault / a / b");
    }

    #[test]
    fn new_notes_start_with_a_replaceable_name() {
        assert_eq!(Action::Create.default_name(Path::new("/v")), "New Note");
        assert_eq!(
            Action::Rename.default_name(Path::new("/v/Idea.md")),
            "Idea.md"
        );
        assert_eq!(Action::Create.submit(), "Create");
        assert_eq!(Action::Move.submit(), "Move here");
    }

    #[test]
    fn ages_read_in_words() {
        assert_eq!(age(5), "just now");
        assert_eq!(age(60), "1 minute ago");
        assert_eq!(age(3 * 3600 + 5), "3 hours ago");
        assert_eq!(age(30 * 3600), "yesterday");
        assert_eq!(age(5 * 86_400), "5 days ago");
        assert_eq!(age(65 * 86_400), "2 months ago");
        assert_eq!(age(800 * 86_400), "2 years ago");
    }

    #[test]
    fn sizes_round_to_a_readable_unit() {
        assert_eq!(size(512), "512 bytes");
        assert_eq!(size(2_400), "2 KB");
        assert_eq!(size(3_240_000), "3.2 MB");
    }
}
