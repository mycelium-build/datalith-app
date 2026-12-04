//! The one string table (architecture §12.5).
//!
//! Every word the apps show comes from `strings/<language>.toml`, embedded here, and reaches the
//! shells resolved inside the view models: a shell never sees a key and holds no UI string.
//! `TextId` names each key once, so a key the code uses but the table lacks, or a key nobody uses,
//! fails `parity_strings_are_complete`. English is the only language for now, as on the desktop.

use std::collections::BTreeMap;
use std::sync::OnceLock;

macro_rules! texts {
    ($($(#[$doc:meta])* $variant:ident => $key:literal,)+) => {
        /// A static string of the table, named after its key.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum TextId {
            $($(#[$doc])* $variant,)+
        }

        impl TextId {
            /// Every string, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The key in `strings/<language>.toml`.
            #[must_use]
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)+
                }
            }

            /// The variant's name, as the sources spell it (`TextId::<name>`).
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }
        }
    };
}

texts! {
    CommandSettingsOpen => "command.settings.open",
    SettingsRootTitle => "settings.root.title",
    SettingGroupGeneral => "setting.group.general",
    SettingGeneralOpenMode => "setting.general.open_mode",
    SettingGeneralOpenModeReading => "setting.general.open_mode.reading",
    SettingGeneralOpenModeEditing => "setting.general.open_mode.editing",
    SettingsThemeTitle => "settings.theme.title",
    SettingsFontsTitle => "settings.fonts.title",
    SettingsLicencesTitle => "settings.licences.title",
    SettingGroupAppearance => "setting.group.appearance",
    SettingGroupAbout => "setting.group.about",
    SettingGroupCustom => "setting.group.custom",
    SettingGroupBuiltIn => "setting.group.built_in",
    SettingAppearanceTheme => "setting.appearance.theme",
    SettingAppearanceFonts => "setting.appearance.fonts",
    SettingAboutVersion => "setting.about.version",
    SettingAboutLicences => "setting.about.licences",
    SettingAboutPrivacy => "setting.about.privacy",
    SettingAboutTerms => "setting.about.terms",
    SettingAboutSource => "setting.about.source",
    SettingThemeMode => "setting.theme.mode",
    SettingThemeModeSystem => "setting.theme.mode.system",
    SettingThemeModeLight => "setting.theme.mode.light",
    SettingThemeModeDark => "setting.theme.mode.dark",
    SettingThemeCustom => "setting.theme.custom",
    SettingThemeBuiltIn => "setting.theme.built_in",
    /// `{family}` and `{mode}`: the Theme row's value on the root page.
    SettingThemeValue => "setting.theme.value",
    SettingFontsVariant => "setting.fonts.variant",
    SettingFontsInterface => "setting.fonts.interface",
    SettingFontsReading => "setting.fonts.reading",
    SettingFontsHeadings => "setting.fonts.headings",
    SettingFontsCode => "setting.fonts.code",
    SettingFontDefault => "setting.font.default",
    /// `{face}`: the family a role gets by default.
    SettingFontDefaultValue => "setting.font.default.value",
    SettingFontSans => "setting.font.sans",
    SettingFontSerif => "setting.font.serif",
    SettingFontMono => "setting.font.mono",
    SettingFontPixeloid => "setting.font.pixeloid",
    SettingLicencesList => "setting.licences.list",
    /// The name of a theme variant's card: `{variant}`.
    ThemeVariantUse => "theme.variant.use",
    ThemeVariantPreview => "theme.variant.preview",
    ThemeFamilyRemove => "theme.family.remove",
    CommandThemeImport => "command.theme.import",
    CommandFontsReset => "command.fonts.reset",
    /// `{reason}`: why a theme file was refused.
    ToastThemeImportFailed => "toast.theme_import_failed",
    CommandFileNewNote => "command.file.new_note",
    CommandFileNewTodo => "command.file.new_todo",
    CommandFileNewBase => "command.file.new_base",
    CommandFileNewFolder => "command.file.new_folder",
    CommandFileRename => "command.file.rename",
    CommandFileMove => "command.file.move",
    CommandFileDuplicate => "command.file.duplicate",
    CommandFileShare => "command.file.share",
    CommandFileCopyPath => "command.file.copy_path",
    CommandFileDelete => "command.file.delete",
    CommandVaultSwitch => "command.vault.switch",
    CommandVaultOpenFolder => "command.vault.open_folder",
    CommandVaultDocumentation => "command.vault.documentation",
    CommandVaultRemove => "command.vault.remove",
    ScreenNoVaultTitle => "screen.no_vault.title",
    SidebarReadOnly => "sidebar.read_only",
    SidebarEmpty => "sidebar.empty",
    NameUntitled => "name.untitled",
    NameNewFolder => "name.new_folder",
    ErrorNameEmpty => "error.name_empty",
    ErrorNameInvalid => "error.name_invalid",
    ErrorNameTaken => "error.name_taken",
    ToastUndo => "toast.undo",
    ToastDeleted => "toast.deleted",
    ToastPathCopied => "toast.path_copied",
    ToastRenamed => "toast.renamed",
    ToastLinksIncomplete => "toast.links_incomplete",
    ToastVaultUnavailable => "toast.vault_unavailable",
    ToastFailed => "toast.failed",
    ToastFileGone => "toast.file_gone",
    ToastLinkFileMissing => "toast.link.file_missing",
    ToastLinkVaultMissing => "toast.link.vault_missing",
    ToastLinkOutsideVaults => "toast.link.outside_vaults",
    ToastVaultKept => "toast.vault_kept",
    ClipCancel => "clip.cancel",
    ClipTitle => "clip.title",
    ClipNameLabel => "clip.name_label",
    ClipDestination => "clip.destination",
    ClipFolderLabel => "clip.folder_label",
    ClipRoot => "clip.root",
    ClipVaultLabel => "clip.vault_label",
    ClipNewFolder => "clip.new_folder",
    ClipUseFolder => "clip.use_folder",
    ClipSave => "clip.save",
    ClipNoVault => "clip.no_vault",
    ClipOpenApp => "clip.open_app",
    ClipSaved => "clip.saved",
    ClipOpen => "clip.open",
    ClipVaultMenu => "clip.vault_menu",
    ShellShortcutsTitle => "shell.shortcuts_title",
    ShellCloseSidebar => "shell.close_sidebar",
    ShellOpenSidebar => "shell.open_sidebar",
    ShellDismiss => "shell.dismiss",
    ToastLinkInvalid => "toast.link.invalid",
    ImageUnavailable => "image.unavailable",
    ShortcutNoteNew => "shortcut.note_new",
    ShortcutFolderNew => "shortcut.folder_new",
    ShortcutSearch => "shortcut.search",
    ShortcutEditToggle => "shortcut.edit_toggle",
    ShortcutNavBack => "shortcut.nav_back",
    ShortcutNavForward => "shortcut.nav_forward",
    ShortcutSettingsOpen => "shortcut.settings_open",
    ShortcutDismiss => "shortcut.dismiss",
    ShortcutBaseViewPrevious => "shortcut.base_view_previous",
    ShortcutBaseViewNext => "shortcut.base_view_next",
    ShortcutTodoSearch => "shortcut.todo_search",
    ShortcutTodoAdd => "shortcut.todo_add",
    ShortcutSearchUp => "shortcut.search_up",
    ShortcutSearchDown => "shortcut.search_down",
    ShortcutSearchOpen => "shortcut.search_open",
    ShortcutSearchClose => "shortcut.search_close",
    ShortcutPriorityUp => "shortcut.priority_up",
    ShortcutPriorityDown => "shortcut.priority_down",
    ShortcutCellCommit => "shortcut.cell_commit",
    ShortcutCellCancel => "shortcut.cell_cancel",
    LongPressNewItems => "long_press.new_items",
    LongPressRowActions => "long_press.row_actions",
    CommandNavBack => "command.nav.back",
    CommandNavForward => "command.nav.forward",
    CommandSidebarToggle => "command.sidebar.toggle",
    CommandNoteEdit => "command.note.edit",
    CommandNoteRead => "command.note.read",
    CommandShare => "command.content.share",
    HintEmpty => "hint.empty",
    NoteEmpty => "note.empty",
    DocumentUnreadable => "document.unreadable",
    ToastLinkNotFound => "toast.link.not_found",
    ToastDocumentKept => "toast.document_kept",
    CommandLinkOpen => "command.link.open",
    CommandLinkCopy => "command.link.copy",
    ReaderEditHere => "reader.edit_here",
    ReaderOpenImage => "reader.open_image",
    EditorLabel => "editor.label",
    CommandEditorUndo => "command.editor.undo",
    CommandEditorWikilink => "command.editor.wikilink",
    CommandEditorTask => "command.editor.task",
    CommandEditorHeading => "command.editor.heading",
    CommandEditorBold => "command.editor.bold",
    CommandEditorItalic => "command.editor.italic",
    CommandEditorIndent => "command.editor.indent",
    CommandEditorOutdent => "command.editor.outdent",
    CommandEditorRedo => "command.editor.redo",
    CommandEditorDone => "command.editor.done",
    ToastNoteOverwritten => "toast.note_overwritten",
    ToastDraftRestored => "toast.draft_restored",
    ToastNoteNotSaved => "toast.note_not_saved",
    ToastDraftRestoredConflict => "toast.draft_restored_conflict",
    ToastNoteRenamedOutside => "toast.note_renamed_outside",
    ToastNoteGoneOutside => "toast.note_gone_outside",
    ScreenSearchTitle => "screen.search.title",
    CommandSearchClose => "command.search.close",
    SearchPlaceholder => "search.placeholder",
    SearchLabel => "search.label",
    SearchRecent => "search.recent",
    SearchHintEmpty => "search.hint.empty",
    SearchHintTooShort => "search.hint.too_short",
    SearchHintNoMatch => "search.hint.no_match",
    SearchIndexing => "search.indexing",
    SearchIndexFailed => "search.index_failed",
    SearchSearching => "search.searching",
    VaultDownloading => "vault.downloading",
    VaultDownloadingCount => "vault.downloading.count",
    VaultIndexingCount => "vault.indexing.count",
    CommandTodoFilter => "command.todo.filter",
    CommandTodoSort => "command.todo.sort",
    CommandTodoShowAll => "command.todo.show.all",
    CommandTodoShowIncomplete => "command.todo.show.incomplete",
    CommandTodoShowCompleted => "command.todo.show.completed",
    CommandTodoShowPriorityA => "command.todo.show.priority_a",
    CommandTodoShowPriorityB => "command.todo.show.priority_b",
    CommandTodoShowPriorityC => "command.todo.show.priority_c",
    CommandTodoSortPriority => "command.todo.sort.priority",
    CommandTodoSortDate => "command.todo.sort.date",
    CommandTodoSortDescription => "command.todo.sort.description",
    CommandTodoSortProject => "command.todo.sort.project",
    CommandTodoSortContext => "command.todo.sort.context",
    CommandTodoSortAscending => "command.todo.sort.ascending",
    CommandTodoSortDescending => "command.todo.sort.descending",
    CommandTodoAddSubtask => "command.todo.add_subtask",
    CommandTodoDelete => "command.todo.delete",
    TodoProgress => "todo.progress",
    TodoEmpty => "todo.empty",
    TodoNoMatch => "todo.no_match",
    TodoParseError => "todo.parse_error",
    TodoSearch => "todo.search",
    TodoAdd => "todo.add",
    TodoComplete => "todo.complete",
    TodoIncomplete => "todo.incomplete",
    TodoSubtasks => "todo.subtasks",
    TodoCollapsed => "todo.collapsed",
    TodoExpanded => "todo.expanded",
    TodoClearSearch => "todo.clear_search",
    TodoClearChip => "todo.clear_chip",
    TodoTaskTitle => "todo.task.title",
    TodoTaskDescription => "todo.task.description",
    TodoTaskPriority => "todo.task.priority",
    TodoTaskPriorityNone => "todo.task.priority_none",
    TodoTaskPriorityUp => "todo.task.priority_up",
    TodoTaskPriorityDown => "todo.task.priority_down",
    TodoTaskDate => "todo.task.date",
    TodoTaskSetDate => "todo.task.set_date",
    TodoTaskClearDate => "todo.task.clear_date",
    ToastTaskDeleted => "toast.task_deleted",
    ToastTodoChanged => "toast.todo_changed",
    CommandBaseViews => "command.base.views",
    CommandBaseEditDefinition => "command.base.edit_definition",
    CommandKanbanNewCard => "command.kanban.new_card",
    BaseLoading => "base.loading",
    BaseError => "base.error",
    BaseEmpty => "base.empty",
    BaseSummary => "base.summary",
    BaseName => "base.name",
    BaseGroupTitle => "base.group_title",
    BaseCellLabel => "base.cell_label",
    BaseDefinitionLabel => "base.definition_label",
    BaseNewCardDefault => "base.new_card_default",
    KanbanMoveTo => "kanban.move_to",
    KanbanNewCardIn => "kanban.new_card_in",
    CommandGraphFit => "command.graph.fit",
    CommandGraphFind => "command.graph.find",
    GraphFindTitle => "graph.find_title",
    GraphCanvas => "graph.canvas",
    GraphOpen => "graph.open",
    GraphNeighbours => "graph.neighbours",
    GraphNodeDescription => "graph.node_description",
}

/// The language every other one falls back to, key by key.
pub const FALLBACK: &str = "en";

/// Every table the core embeds, by language subtag. A file of `strings/` that is not listed here
/// fails `parity_strings_are_complete`.
pub const LOCALES: &[(&str, &str)] = &[(FALLBACK, include_str!("../strings/en.toml"))];

/// One language's table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringTable {
    /// App strings, by key.
    pub texts: BTreeMap<String, String>,
    /// The `[platform]` names: the app and the share target, which the platform files must hold.
    pub platform_names: BTreeMap<String, String>,
}

/// Reads a table: top-level keys are app strings, `[platform]` holds the platform names, and
/// anything else is refused.
///
/// # Errors
/// The text is not TOML, or holds a value that is not a string.
pub fn parse(source: &str) -> Result<StringTable, String> {
    let table: toml::Table = source
        .parse()
        .map_err(|error: toml::de::Error| error.to_string())?;
    let mut out = StringTable::default();
    for (key, value) in table {
        match value {
            toml::Value::String(text) => {
                out.texts.insert(key, text);
            }
            toml::Value::Table(platform) if key == "platform" => {
                for (name, value) in platform {
                    let toml::Value::String(text) = value else {
                        return Err(format!("platform.{name}: expected a string"));
                    };
                    out.platform_names.insert(name, text);
                }
            }
            other => {
                return Err(format!(
                    "{key}: expected a string, found {}",
                    other.type_str()
                ));
            }
        }
    }
    Ok(out)
}

fn tables() -> &'static [(&'static str, StringTable)] {
    static TABLES: OnceLock<Vec<(&'static str, StringTable)>> = OnceLock::new();
    TABLES.get_or_init(|| {
        LOCALES
            .iter()
            // A table that does not parse resolves to keys; the parity tests refuse it first.
            .map(|(language, source)| (*language, parse(source).unwrap_or_default()))
            .collect()
    })
}

/// The language subtag of a BCP 47 tag, lower-cased: `fr-CA` and `fr_CA` give `fr`.
fn language(locale: &str) -> String {
    locale
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The text of `id` in the language of `locale`, else in English, else its key.
#[must_use]
pub fn text(id: TextId, locale: &str) -> &'static str {
    let language = language(locale);
    let find = |wanted: &str| {
        tables()
            .iter()
            .find(|(name, _)| *name == wanted)
            .and_then(|(_, table)| table.texts.get(id.key()))
            .map(String::as_str)
    };
    find(&language)
        .or_else(|| find(FALLBACK))
        .unwrap_or_else(|| id.key())
}

/// The text of `id` with each `{name}` replaced by its value in `values`.
#[must_use]
pub fn format(id: TextId, locale: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(text(id, locale).to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
}

#[cfg(test)]
mod tests {
    use super::{TextId, format, language, parse, text};

    #[test]
    fn placeholders_are_replaced() {
        assert_eq!(
            format(TextId::ToastDeleted, "en", &[("name", "Basics.md")]),
            "Deleted Basics.md"
        );
    }

    #[test]
    fn locales_fall_back_to_english() {
        assert_eq!(language("fr-CA"), "fr");
        assert_eq!(language("pt_BR"), "pt");
        assert_eq!(text(TextId::CommandSettingsOpen, "en-GB"), "Settings");
        assert_eq!(text(TextId::CommandSettingsOpen, "fr-FR"), "Settings");
        assert_eq!(text(TextId::CommandSettingsOpen, ""), "Settings");
    }

    #[test]
    fn only_strings_are_accepted() {
        assert!(parse("\"a.b\" = \"x\"\n[platform]\napp_name = \"y\"").is_ok());
        assert!(parse("a = 1").is_err());
        assert!(parse("[other]\na = \"x\"").is_err());
        assert!(parse("[platform]\napp_name = 1").is_err());
    }
}
