//! What a long press on the tree offers, and the sheets that carry it out:
//! a name for what is created or renamed, a folder to move to, a toast that
//! undoes a delete. Every sheet is the host's own: see `sheet.rs`.
use super::controls::Target;
use super::sheet::{self, Field, Haptic, Open, Pick, Purpose, Row, Sheet, Toast};
use super::{Command, Workspace, name, title};
use datalith_vault::{file_ops, source};
use gpui_kit::{Context, Window};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

/// The action carried by the current Undo toast.
pub(super) enum ToastUndo {
    File,
    Task(datalith_ui::handler::TaskDeletion),
}

/// What a name sheet names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Note,
    Todo,
    Base,
    Folder,
    Rename,
}

impl NameKind {
    const fn title(self) -> &'static str {
        match self {
            Self::Note => "New note",
            Self::Todo => "New todo list",
            Self::Base => "New base",
            Self::Folder => "New folder",
            Self::Rename => "Rename",
        }
    }
    const fn submit(self) -> &'static str {
        match self {
            Self::Rename => "Rename",
            _ => "Create",
        }
    }
    /// The extension a new file of this kind gets when its name has none.
    const fn extension(self) -> Option<&'static str> {
        match self {
            Self::Note => Some("md"),
            Self::Todo => Some("todotxt"),
            Self::Base => Some("base"),
            Self::Folder | Self::Rename => None,
        }
    }
    const fn content(self) -> &'static str {
        match self {
            Self::Base => file_ops::NEW_BASE_CONTENT,
            _ => "",
        }
    }
    const fn of(command: Command) -> Option<Self> {
        Some(match command {
            Command::NewNote => Self::Note,
            Command::NewTodo => Self::Todo,
            Command::NewBase => Self::Base,
            Command::NewFolder => Self::Folder,
            Command::Rename => Self::Rename,
            _ => return None,
        })
    }
}

/// A name sheet: what it names, and the folder it creates in, or the item
/// it renames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Naming {
    pub kind: NameKind,
    pub target: PathBuf,
}

/// The name a new item starts with, ready to be typed over: the desktop's,
/// as "New Note", numbered as the desktop numbers it when taken in `dir`.
fn default_name(kind: NameKind, dir: &Path) -> String {
    let base = match kind {
        NameKind::Note => file_ops::NEW_NOTE_NAME,
        NameKind::Todo => file_ops::NEW_TODO_LIST_NAME,
        NameKind::Base => file_ops::NEW_BASE_NAME,
        NameKind::Folder | NameKind::Rename => file_ops::NEW_FOLDER_NAME,
    };
    let Some(ext) = kind.extension() else {
        return name(&datalith_vault::path::unique_path(dir, base));
    };
    datalith_vault::path::unique_path(dir, &format!("{base}.{ext}"))
        .file_stem()
        .map_or_else(|| base.to_owned(), |s| s.to_string_lossy().into_owned())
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

/// The file a name sheet makes: `text` with the kind's extension unless it
/// already has one (a note may be named `log.txt`; a list stays a list).
fn file_name(kind: NameKind, text: &str) -> String {
    match kind.extension() {
        Some(ext) if kind == NameKind::Note && Path::new(text).extension().is_none() => {
            format!("{text}.{ext}")
        }
        Some(ext)
            if kind != NameKind::Note
                && !Path::new(text)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext)) =>
        {
            format!("{text}.{ext}")
        }
        _ => text.to_owned(),
    }
}

/// Every folder of the vault, depth first, each with its depth under the
/// root and whether `target` can move there: not its own folder, not itself
/// or a folder inside it. Nothing hidden or linked. Without recursion: an
/// iPhone's main thread has a small stack.
fn destinations(root: &Path, target: &Path) -> Vec<(PathBuf, u16, bool)> {
    let current = target.parent();
    let filesystem = !source::is_provider(root) && !source::is_read_only(root);
    let mut found = Vec::new();
    let mut stack = vec![(root.to_owned(), 0_u16)];
    while let Some((dir, depth)) = stack.pop() {
        let mut children: Vec<PathBuf> = source::read_dir_with_types(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|(p, folder)| {
                *folder && (!filesystem || !p.is_symlink()) && !name(p).starts_with('.')
            })
            .map(|(path, _)| path)
            .collect();
        children.sort_by_cached_key(|p| name(p).to_lowercase());
        stack.extend(
            children
                .into_iter()
                .rev()
                .map(|p| (p, depth.saturating_add(1))),
        );
        let allowed = Some(dir.as_path()) != current && !dir.starts_with(target);
        found.push((dir, depth, allowed));
    }
    found
}

/// A path as the vault knows it: relative to its root, with `/` between
/// folders on every platform.
fn vault_relative(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The pixel icon of an item's type, as its row in the tree shows it.
pub fn type_icon(path: &Path, folder: bool) -> &'static str {
    if folder {
        return "folder";
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("md" | "markdown") => "note",
        Some("todotxt") => "todo",
        Some("base") => "base",
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp") => "image",
        _ => "file",
    }
}

impl Workspace {
    /// The row whose sheet is open, which stays lifted in the tree.
    pub(crate) fn menu_target(&self) -> Option<&Path> {
        match self.sheet.as_ref().map(|s| &s.purpose) {
            Some(Purpose::Actions(Some(target))) => Some(target),
            _ => None,
        }
    }

    /// Shows a sheet, in place of none: a sheet answers before the next.
    pub(super) fn present_sheet(&mut self, mut open: Open, cx: &mut Context<Self>) {
        self.sheet_id = self.sheet_id.wrapping_add(1);
        open.sheet.id = self.sheet_id;
        open.sheet.dress(cx);
        match crate::commands::present_sheet(&open.sheet) {
            Ok(()) => self.sheet = Some(open),
            Err(e) => self.message = Some(e.to_string()),
        }
        cx.notify();
    }

    /// The sheet of a long press on a row, or on the vault's name. The row
    /// lifts with a light haptic, then the sheet rises.
    pub(crate) fn show_file_actions(
        &mut self,
        path: &Path,
        directory: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let target = if path == root {
            Target::Root
        } else if directory {
            Target::Folder
        } else {
            Target::File
        };
        let sections = Command::for_target(target, source::is_read_only(&root));
        if sections.is_empty() {
            return;
        }
        w.dismiss_virtual_keyboard();
        crate::commands::haptic(Haptic::LongPress);
        self.press = None;
        let picks = sections
            .iter()
            .flatten()
            .map(|c| Pick::Command(*c, Some(path.to_owned())))
            .collect();
        let sheet = Sheet {
            title: Some(if target == Target::Root {
                self.folder_name(path)
            } else {
                title(path)
            }),
            icon: sheet::pixel_icon(type_icon(path, directory)),
            sections: sections
                .into_iter()
                .map(|s| s.into_iter().map(Row::command).collect())
                .collect(),
            ..Sheet::default()
        };
        let purpose = Purpose::Actions((target != Target::Root).then(|| path.to_owned()));
        self.present_sheet(Open::new(purpose, sheet, picks), cx);
    }

    /// The sheet of a long press on the space under the tree: what creates,
    /// at the top of the vault.
    pub(crate) fn show_root_actions(&mut self, w: &Window, cx: &mut Context<Self>) {
        if let Some(root) = self.root.clone() {
            self.show_file_actions(&root, true, w, cx);
        }
    }

    pub(super) fn show_new_file_types(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(dir) = self
            .creation_folder(None)
            .filter(|dir| !source::is_read_only(dir))
        else {
            return;
        };
        w.dismiss_virtual_keyboard();
        crate::commands::haptic(Haptic::LongPress);
        let types = [Command::NewTodo, Command::NewBase];
        let sheet = Sheet {
            sections: vec![types.into_iter().map(Row::command).collect()],
            ..Sheet::default()
        };
        let picks = types
            .into_iter()
            .map(|kind| Pick::Command(kind, Some(dir.clone())))
            .collect();
        self.present_sheet(Open::new(Purpose::Actions(None), sheet, picks), cx);
    }

    /// A command of a sheet or a bar that acts on a file: `target`, or the
    /// open document without one.
    pub(super) fn perform_file_action(
        &mut self,
        path: PathBuf,
        command: Command,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if !path.starts_with(&root) {
            return;
        }
        if command == Command::CopyPath {
            self.copy_path(&root, &path, cx);
            return;
        }
        if source::is_read_only(&root) {
            return;
        }
        match command {
            Command::Rename => self.begin_naming(NameKind::Rename, path, cx),
            Command::Move => self.begin_move(&root, path, cx),
            Command::Delete => self.remove_file(&path, cx),
            Command::Duplicate => match file_ops::duplicate(&path) {
                Ok(copy) => {
                    self.flash = Some((copy.clone(), Instant::now()));
                    self.changed_files(vec![copy], cx);
                }
                Err(e) => {
                    self.message = Some(e.to_string());
                    cx.notify();
                }
            },
            _ => {}
        }
    }

    fn copy_path(&mut self, root: &Path, path: &Path, cx: &mut Context<Self>) {
        let Some(relative) = vault_relative(root, path) else {
            return;
        };
        // Android 13 and later confirm a copy with a preview of their own:
        // a toast of ours would say it twice, over it.
        #[cfg(target_os = "android")]
        let confirmed = crate::android_folder::system_confirms_copy();
        #[cfg(not(target_os = "android"))]
        let confirmed = false;
        match crate::commands::copy_text(&relative) {
            Ok(()) if !confirmed => self.show_toast("Path copied".into(), None, cx),
            Ok(()) => {}
            Err(e) => self.message = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Where a new item goes: the folder whose sheet asked for it, else the
    /// open document's folder, else the top of the vault.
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

    /// Asks for the name of a new item of `command`'s kind: see
    /// `creation_folder` for where it goes.
    pub(super) fn begin_creation(
        &mut self,
        command: Command,
        target: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let (Some(kind), Some(dir)) = (NameKind::of(command), self.creation_folder(target)) {
            self.begin_naming(kind, dir, cx);
        }
    }

    /// The sheet with one name field, the keyboard up and the name selected
    /// without its extension.
    fn begin_naming(&mut self, kind: NameKind, target: PathBuf, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if source::is_read_only(&root) || !target.starts_with(&root) {
            return;
        }
        let value = if kind == NameKind::Rename {
            name(&target)
        } else {
            default_name(kind, &target)
        };
        let sheet = Sheet {
            title: Some(kind.title().to_owned()),
            field: Some(Field {
                selection: sheet::stem_selection(&value),
                value,
                placeholder: "Name",
                error: None,
                submit: kind.submit(),
            }),
            ..Sheet::default()
        };
        let naming = Naming { kind, target };
        self.present_sheet(Open::new(Purpose::Name(naming), sheet, Vec::new()), cx);
    }

    /// The full-height "Move to…" sheet: every folder, the vault first. The
    /// item's own folder, the item and what it holds are shown but inert.
    fn begin_move(&mut self, root: &Path, target: PathBuf, cx: &mut Context<Self>) {
        let folders = destinations(root, &target);
        let mut rows = Vec::new();
        let mut picks = Vec::new();
        for (dir, depth, allowed) in folders {
            rows.push(Row {
                label: if depth == 0 {
                    self.folder_name(&dir)
                } else {
                    name(&dir)
                },
                icon: sheet::pixel_icon("folder"),
                disabled: !allowed,
                depth,
                ..Row::default()
            });
            picks.push(Pick::MoveTo(dir));
        }
        let sheet = Sheet {
            title: Some("Move to…".into()),
            large: true,
            sections: vec![rows],
            ..Sheet::default()
        };
        self.present_sheet(Open::new(Purpose::Move(target), sheet, picks), cx);
    }

    /// Moves `target` into `dir`, rewriting the links to it as a rename does.
    fn move_into(&mut self, target: &Path, dir: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let destination = dir.join(name(target));
        if destination == target || dir.starts_with(target) {
            return;
        }
        if source::exists(&destination) {
            self.message = Some(format!("“{}” already exists there", name(&destination)));
            cx.notify();
            return;
        }
        match self.relocate(target, &destination, w, cx) {
            Ok(()) => crate::commands::haptic(Haptic::Commit),
            Err(e) => {
                self.message = Some(e.to_string());
                cx.notify();
            }
        }
    }

    /// Renames or moves `old` to `new`: links are rewritten, the tree keeps
    /// its open folders, and a document open from there stays on screen.
    fn relocate(
        &mut self,
        old: &Path,
        new: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let catalog = self
            .catalog
            .clone()
            .ok_or_else(|| anyhow::anyhow!("The vault is not open"))?;
        // `join("")` would add a trailing "/" to a file.
        let reopen = self
            .active
            .as_ref()
            .and_then(|p| p.strip_prefix(old).ok())
            .map(|rest| {
                if rest.as_os_str().is_empty() {
                    new.to_owned()
                } else {
                    new.join(rest)
                }
            });
        file_ops::rename(&catalog, old, new)?;
        self.forget_files(old);
        if let Some(tree) = self.folders.first_mut() {
            tree.renamed(old, new);
            tree.expand_to(new);
        }
        self.message = None;
        self.flash = Some((new.to_owned(), Instant::now()));
        self.changed_files(vec![old.to_owned(), new.to_owned()], cx);
        if let Some(path) = reopen {
            // Back where it was, in place: no new step of history.
            let restoring = std::mem::replace(&mut self.restoring, true);
            self.open(path, w, cx);
            self.restoring = restoring;
        }
        Ok(())
    }

    /// Return in a name sheet: the item is created or renamed, or the sheet
    /// says why not and stays.
    fn submit_name(
        &mut self,
        naming: &Naming,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let text = text.trim();
        validate_name(text).map_err(str::to_owned)?;
        let kind = naming.kind;
        let (dir, file) = if kind == NameKind::Rename {
            let dir = naming
                .target
                .parent()
                .ok_or_else(|| "This item cannot be renamed".to_owned())?;
            (dir.to_owned(), text.to_owned())
        } else {
            (naming.target.clone(), file_name(kind, text))
        };
        let destination = dir.join(&file);
        if destination == naming.target {
            return Ok(());
        }
        // A rename may change only the case of a name, on a disk that
        // ignores case: that is the same file, not a clash.
        let same_file = kind == NameKind::Rename
            && name(&naming.target).eq_ignore_ascii_case(&file)
            && source::exists(&destination);
        if source::exists(&destination) && !same_file {
            return Err(format!("“{file}” already exists here"));
        }
        match kind {
            NameKind::Rename => self
                .relocate(&naming.target, &destination, w, cx)
                .map_err(|e| e.to_string())?,
            NameKind::Folder => {
                source::create_dir(&destination).map_err(|e| e.to_string())?;
                self.created(&destination, None, cx);
            }
            NameKind::Note | NameKind::Todo | NameKind::Base => {
                let created =
                    file_ops::create(&dir, &file, kind.content()).map_err(|e| e.to_string())?;
                // A note is for writing: it opens in Edit with the keyboard,
                // once the sheet has gone. A list or a base opens as it is.
                self.created(&created, Some(kind == NameKind::Note), cx);
            }
        }
        Ok(())
    }

    /// A new item shows in the tree: its folder opens and its row flashes.
    /// `open` opens a new file, in Edit when it is true, after the sheet.
    fn created(&mut self, path: &Path, open: Option<bool>, cx: &mut Context<Self>) {
        if let Some(tree) = self.folders.first_mut() {
            tree.expand_to(path);
            tree.reveal(path);
        }
        self.flash = Some((path.to_owned(), Instant::now()));
        self.after_sheet = open.map(|edit| (path.to_owned(), edit));
        self.changed_files(vec![path.to_owned()], cx);
    }

    fn toggle_sheet_row(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.sheet.as_mut() else {
            return;
        };
        let Some(row) = open
            .sheet
            .sections
            .iter_mut()
            .flatten()
            .nth(ix)
            .filter(|r| r.toggle)
        else {
            return;
        };
        let Some(pick) = open.picks.get(ix).cloned() else {
            return;
        };
        let purpose = open.purpose.clone();
        row.checked = !row.checked;
        open.sheet.dress(cx);
        if let Err(e) = crate::commands::update_sheet(&open.sheet) {
            self.message = Some(e.to_string());
        }
        self.pick(pick, &purpose, w, cx);
    }

    /// The host says what was done with the sheet of `id`.
    pub(crate) fn sheet_answered(
        &mut self,
        id: u64,
        event: sheet::Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sheet.as_ref().is_none_or(|s| s.sheet.id != id) {
            // Dismissed after its work was done: what waited for it runs.
            if event == sheet::Event::Dismissed && id == self.sheet_id {
                self.after_sheet_closed(w, cx);
            }
            return;
        }
        match event {
            sheet::Event::Row(ix) => {
                let Some(open) = self.sheet.take() else {
                    return;
                };
                cx.notify();
                if let Some(pick) = open.picks.get(ix).cloned() {
                    self.pick(pick, &open.purpose, w, cx);
                }
            }
            sheet::Event::Date(date) => {
                if let Some(Open {
                    purpose:
                        Purpose::TaskDate {
                            path,
                            index,
                            description,
                        },
                    ..
                }) = self.sheet.take()
                    && self.active.as_ref() == Some(&path)
                {
                    self.touch_command(
                        datalith_ui::handler::TouchCommand::SetTaskDate {
                            index,
                            description,
                            date,
                        },
                        w,
                        cx,
                    );
                }
            }
            sheet::Event::Toggle(ix) => self.toggle_sheet_row(ix, w, cx),
            sheet::Event::Remove(ix) => {
                #[cfg(any(target_os = "ios", target_os = "android"))]
                if let Some(Pick::Recent { id, .. }) =
                    self.sheet.as_ref().and_then(|s| s.picks.get(ix)).cloned()
                {
                    self.remove_recent(&id, w, cx);
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                let _ = ix;
            }
            sheet::Event::Submit(text) => {
                let Some(Purpose::Name(naming)) = self.sheet.as_ref().map(|s| s.purpose.clone())
                else {
                    return;
                };
                match self.submit_name(&naming, &text, w, cx) {
                    Ok(()) => {
                        self.sheet = None;
                        if let Err(e) = crate::commands::close_sheet() {
                            self.message = Some(e.to_string());
                        }
                    }
                    Err(error) => {
                        if let Some(open) = self.sheet.as_mut()
                            && let Some(field) = open.sheet.field.as_mut()
                        {
                            field.value = text;
                            field.selection = [0, 0];
                            field.error = Some(error);
                            if let Err(e) = crate::commands::update_sheet(&open.sheet) {
                                self.message = Some(e.to_string());
                            }
                        }
                    }
                }
                cx.notify();
            }
            sheet::Event::Dismissed => {
                self.sheet = None;
                self.after_sheet_closed(w, cx);
                cx.notify();
            }
        }
    }

    /// Opens what a name sheet created, now that the sheet is gone and the
    /// keyboard can move to the note.
    fn after_sheet_closed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((path, edit)) = self.after_sheet.take() else {
            return;
        };
        self.open_from_sidebar(path, w, cx);
        if edit
            && self.current().is_some_and(|d| {
                !d.handler.read(cx).is_editing() && !d.handler.read(cx).is_read_only()
            })
        {
            self.toggle_mode(w, cx);
        }
    }

    fn pick(&mut self, pick: Pick, purpose: &Purpose, w: &mut Window, cx: &mut Context<Self>) {
        match pick {
            Pick::Command(command, target) => self.run_in_place(command, target, w, cx),
            Pick::DocumentCommand(command) => {
                if let Purpose::DocumentOptions(path) = purpose
                    && self.active.as_ref() == Some(path)
                {
                    self.touch_command(command, w, cx);
                }
            }
            Pick::BaseView(name) => {
                if let Purpose::DocumentOptions(path) = purpose
                    && let Some(doc) = self.current().filter(|doc| &doc.path == path)
                {
                    doc.handler
                        .update(cx, |handler, cx| handler.pick_base_view(name, cx));
                }
            }
            Pick::ThemeVariant(variant) => self.set_variant(variant, w, cx),
            Pick::EditNotes(edit) => {
                self.preferences.edit_notes = edit;
                self.save_preferences(cx);
            }
            Pick::MoveTo(dir) => {
                if let Purpose::Move(target) = purpose {
                    self.move_into(target, &dir, w, cx);
                }
            }
            Pick::Vault(root) => {
                if self.root.as_ref() != Some(&root) {
                    self.switch_vault(root, false, w, cx);
                }
            }
            #[cfg(any(target_os = "ios", target_os = "android"))]
            Pick::Recent { grant, id } => self.open_recent(&grant, &id, w, cx),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            Pick::OpenFolder => Self::pick_folder(w, cx),
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            Pick::Recent { .. } | Pick::OpenFolder => {}
            Pick::Drafts => self.open_page(super::Page::Drafts, w, cx),
        }
    }

    /// Runs a command chosen in a sheet over the sidebar, which stays open:
    /// the tree shows what the command did.
    pub(super) fn run_in_place(
        &mut self,
        command: Command,
        target: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::NewNote | Command::NewTodo | Command::NewBase | Command::NewFolder => {
                self.begin_creation(command, target, cx);
            }
            Command::Rename
            | Command::Move
            | Command::Duplicate
            | Command::Delete
            | Command::CopyPath => {
                if let Some(path) = target.or_else(|| self.current().map(|d| d.path.clone())) {
                    self.perform_file_action(path, command, cx);
                }
            }
            _ => self.run(command, target, w, cx),
        }
    }

    /// Shows the toast above the bar: `message`, and Undo when `undo`.
    pub(super) fn show_toast(
        &mut self,
        message: String,
        undo: Option<ToastUndo>,
        cx: &Context<Self>,
    ) {
        self.toast_id = self.toast_id.wrapping_add(1);
        let toast = Toast {
            id: self.toast_id,
            message,
            action: undo.as_ref().map(|_| "Undo"),
            bottom: Self::toast_clearance(cx),
            palette: Some(sheet::Palette::of(cx)),
        };
        self.toast_undo = undo;
        if let Err(e) = crate::commands::toast(&toast) {
            self.message = Some(e.to_string());
        }
    }

    /// Where the toast sits above the bar Android draws in GPUI, in points.
    /// `UIKit` knows its own toolbar.
    #[cfg_attr(
        target_os = "ios",
        allow(unused_variables, clippy::missing_const_for_fn)
    )]
    fn toast_clearance(cx: &Context<Self>) -> f32 {
        #[cfg(not(target_os = "ios"))]
        {
            super::bar::clearance_points(cx)
        }
        #[cfg(target_os = "ios")]
        {
            0.
        }
    }

    /// The toast's action was tapped: Undo, if it is still the latest one.
    pub(crate) fn toast_answered(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if id != self.toast_id {
            return;
        }
        match self.toast_undo.take() {
            Some(ToastUndo::File) => self.undo(w, cx),
            Some(ToastUndo::Task(deletion)) => match deletion.restore() {
                Ok(path) => {
                    self.refresh_document(path, w, cx);
                    self.changed_files(vec![path.to_owned()], cx);
                }
                Err(error) => self.show_toast(error.to_string(), None, cx),
            },
            None => {}
        }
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
        let path = dir.join(file_name(NameKind::Note, name));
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
    /// Deletes at once, without asking: the toast offers Undo instead.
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
                let folder = source::is_dir(path);
                let label = if folder { name(path) } else { title(path) };
                self.show_toast(format!("“{label}” deleted"), Some(ToastUndo::File), cx);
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
    fn a_name_gets_the_extension_of_its_kind() {
        assert_eq!(file_name(NameKind::Note, "Ideas"), "Ideas.md");
        assert_eq!(file_name(NameKind::Note, "log.txt"), "log.txt");
        assert_eq!(file_name(NameKind::Todo, "Groceries"), "Groceries.todotxt");
        assert_eq!(file_name(NameKind::Todo, "a.todotxt"), "a.todotxt");
        assert_eq!(file_name(NameKind::Base, "Books.v2"), "Books.v2.base");
        assert_eq!(file_name(NameKind::Folder, "Work"), "Work");
        assert_eq!(file_name(NameKind::Rename, "Plan.md"), "Plan.md");
    }

    #[test]
    fn a_new_item_is_named_as_on_the_desktop_and_never_taken() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        anyhow::ensure!(default_name(NameKind::Note, dir.path()) == "New Note");
        std::fs::write(dir.path().join("New Note.md"), "")?;
        anyhow::ensure!(default_name(NameKind::Note, dir.path()) == "New Note 1");
        std::fs::write(dir.path().join("New Note 1.md"), "")?;
        anyhow::ensure!(default_name(NameKind::Note, dir.path()) == "New Note 2");
        anyhow::ensure!(default_name(NameKind::Todo, dir.path()) == "New Todo List");
        anyhow::ensure!(default_name(NameKind::Base, dir.path()) == "New Base");
        std::fs::create_dir(dir.path().join("New Folder"))?;
        anyhow::ensure!(default_name(NameKind::Folder, dir.path()) == "New Folder 1");
        Ok(())
    }

    #[test]
    fn a_move_lists_every_folder_and_disables_where_it_cannot_go() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for d in ["A/Inner", "B", ".git"] {
            std::fs::create_dir_all(root.join(d))?;
        }
        let found: Vec<(String, u16, bool)> = destinations(root, &root.join("A"))
            .into_iter()
            .map(|(p, depth, allowed)| {
                (
                    p.strip_prefix(root).unwrap_or(&p).display().to_string(),
                    depth,
                    allowed,
                )
            })
            .collect();
        // The root holds A already; A and what it holds cannot take it.
        anyhow::ensure!(
            found
                == [
                    (String::new(), 0, false),
                    ("A".into(), 1, false),
                    ("A/Inner".into(), 2, false),
                    ("B".into(), 1, true)
                ],
            "{found:?}"
        );
        let note = destinations(root, &root.join("A/note.md"));
        let allowed: Vec<bool> = note.iter().map(|(_, _, a)| *a).collect();
        anyhow::ensure!(allowed == [true, false, true, true], "{allowed:?}");
        Ok(())
    }

    #[test]
    fn a_path_is_copied_relative_to_the_vault_with_slashes() {
        let root = Path::new("/v");
        assert_eq!(
            vault_relative(root, Path::new("/v/folder/Note.md")).as_deref(),
            Some("folder/Note.md")
        );
        assert_eq!(vault_relative(root, root), None);
        assert_eq!(vault_relative(root, Path::new("/elsewhere")), None);
    }

    #[test]
    fn each_type_has_its_pixel_icon() {
        assert_eq!(type_icon(Path::new("a/b"), true), "folder");
        assert_eq!(type_icon(Path::new("Plan.md"), false), "note");
        assert_eq!(type_icon(Path::new("list.todotxt"), false), "todo");
        assert_eq!(type_icon(Path::new("Books.base"), false), "base");
        assert_eq!(type_icon(Path::new("cover.PNG"), false), "image");
        assert_eq!(type_icon(Path::new("LICENSE"), false), "file");
    }
}
