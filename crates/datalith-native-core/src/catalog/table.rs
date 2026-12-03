//! The catalog's rows: where each command sits, the settings schema and the walk states.
//!
//! Each slice's `C` milestone adds its rows here; `UPDATE_GOLDEN=1 cargo test -p
//! datalith-native-core --test parity_catalog` then writes them into the manifest.

use super::{
    Availability, ChoiceSpec, CommandId, Placement, SettingId, SettingKind, SettingSpec,
    SettingValue, SettingsPageId, SurfaceId,
};
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
use super::{ScreenId, WalkSpec, WalkVault};
use crate::strings::TextId;
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
use crate::view::LayoutClass;

/// Every command's place. A command with none (and no shortcut) fails `parity_catalog_is_closed`.
///
/// The sidebar toolbar greys a write action it cannot run (spec §5.12, iOS §4.11); the sheets hide
/// them in a read-only vault (spec §5.1, iOS §4.1). Creation rows are on folders and the empty tree
/// only: a file's long press acts on the file (iOS §4.1), and New note's long press offers the
/// other new items.
pub const COMMAND_PLACEMENTS: &[Placement] = &[
    Placement {
        surface: SurfaceId::SidebarHeader,
        group: 0,
        order: 0,
        command: CommandId::VaultSwitch,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::SidebarToolbar,
        group: 0,
        order: 0,
        command: CommandId::FileNewNote,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::SidebarToolbar,
        group: 0,
        order: 1,
        command: CommandId::FileNewFolder,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::SidebarToolbar,
        group: 0,
        order: 2,
        command: CommandId::FileRename,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::SidebarToolbar,
        group: 1,
        order: 0,
        command: CommandId::SettingsOpen,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::FileActions,
        group: 0,
        order: 0,
        command: CommandId::FileRename,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FileActions,
        group: 0,
        order: 1,
        command: CommandId::FileMove,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FileActions,
        group: 0,
        order: 2,
        command: CommandId::FileDuplicate,
        availability: Availability::Writable,
    },
    // Share… sits above Copy vault-relative path, in a read-only vault too (iOS §4.11).
    Placement {
        surface: SurfaceId::FileActions,
        group: 1,
        order: 0,
        command: CommandId::FileShare,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::FileActions,
        group: 1,
        order: 1,
        command: CommandId::FileCopyPath,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::FileActions,
        group: 2,
        order: 0,
        command: CommandId::FileDelete,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 0,
        order: 0,
        command: CommandId::FileNewNote,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 0,
        order: 1,
        command: CommandId::FileNewTodo,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 0,
        order: 2,
        command: CommandId::FileNewBase,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 0,
        order: 3,
        command: CommandId::FileNewFolder,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 1,
        order: 0,
        command: CommandId::FileRename,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 1,
        order: 1,
        command: CommandId::FileMove,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 1,
        order: 2,
        command: CommandId::FileDuplicate,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 2,
        order: 0,
        command: CommandId::FileCopyPath,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::FolderActions,
        group: 3,
        order: 0,
        command: CommandId::FileDelete,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::TreeActions,
        group: 0,
        order: 0,
        command: CommandId::FileNewNote,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::TreeActions,
        group: 0,
        order: 1,
        command: CommandId::FileNewTodo,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::TreeActions,
        group: 0,
        order: 2,
        command: CommandId::FileNewBase,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::TreeActions,
        group: 0,
        order: 3,
        command: CommandId::FileNewFolder,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::NewItem,
        group: 0,
        order: 0,
        command: CommandId::FileNewTodo,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::NewItem,
        group: 0,
        order: 1,
        command: CommandId::FileNewBase,
        availability: Availability::Writable,
    },
    Placement {
        surface: SurfaceId::VaultSwitcher,
        group: 0,
        order: 0,
        command: CommandId::VaultOpenDocumentation,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::VaultSwitcher,
        group: 0,
        order: 1,
        command: CommandId::VaultOpenFolder,
        availability: Availability::Always,
    },
    Placement {
        surface: SurfaceId::VaultRow,
        group: 0,
        order: 0,
        command: CommandId::VaultRemove,
        availability: Availability::Always,
    },
    // The first run offers one button, Open folder (spec §3.12, iOS §2.1); the documentation is
    // in the vault switcher.
    Placement {
        surface: SurfaceId::NoVault,
        group: 0,
        order: 0,
        command: CommandId::VaultOpenFolder,
        availability: Availability::Always,
    },
];

/// The items a long press acts on, by surface: New note's on the sidebar toolbar offers the other
/// new items (iOS §4.11). Each shell attaches a long press to these and to no other item.
///
/// Each has a name, the `VoiceOver` and `TalkBack` action that does the same.
pub const LONG_PRESSES: &[(SurfaceId, CommandId, TextId)] = &[(
    SurfaceId::SidebarToolbar,
    CommandId::FileNewNote,
    TextId::LongPressNewItems,
)];

/// The settings schema (§12.4). S8C completes it from the table there.
pub const SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::GeneralOpenMode,
    key: "general.open_mode",
    page: SettingsPageId::Root,
    group: Some(TextId::SettingGroupGeneral),
    order: 0,
    label: TextId::SettingGeneralOpenMode,
    kind: SettingKind::Choice {
        options: &[
            ChoiceSpec {
                key: "reading",
                label: TextId::SettingGeneralOpenModeReading,
            },
            ChoiceSpec {
                key: "editing",
                label: TextId::SettingGeneralOpenModeEditing,
            },
        ],
    },
    default: SettingValue::Choice("reading"),
    availability: Availability::Always,
}];

/// The parity walk's states, one per screen and surface at least (§12.7).
///
/// `Action::ParityShow` prepares each on a writable copy of the bundled docs vault, or on the docs vault itself for the
/// read-only states. Debug builds only.
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
pub const WALK: &[WalkSpec] = &[
    WalkSpec {
        key: "no_vault",
        screen: ScreenId::NoVault,
        vault: WalkVault::None,
        writable: false,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: None,
        sheet: None,
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sidebar",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: None,
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sidebar.no_file",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: None,
        sheet: None,
        target: None,
        disabled: &[CommandId::FileRename],
        marked: &[],
    },
    WalkSpec {
        key: "sidebar.read_only",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Documentation,
        writable: false,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: None,
        target: None,
        disabled: &[
            CommandId::FileNewNote,
            CommandId::FileNewFolder,
            CommandId::FileRename,
        ],
        marked: &[],
    },
    WalkSpec {
        key: "sidebar.wide",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Wide,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: None,
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.file_actions",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::FileActions),
        target: Some("Basics.md"),
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.file_actions.read_only",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Documentation,
        writable: false,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::FileActions),
        target: Some("Basics.md"),
        disabled: &[
            CommandId::FileNewNote,
            CommandId::FileNewFolder,
            CommandId::FileRename,
        ],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.folder_actions",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::FolderActions),
        target: Some("formats"),
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.tree_actions",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::TreeActions),
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.new_item",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::NewItem),
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.vaults",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Copy,
        writable: true,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::VaultSwitcher),
        target: None,
        disabled: &[],
        marked: &[],
    },
    WalkSpec {
        key: "sheet.vaults.documentation",
        screen: ScreenId::Sidebar,
        vault: WalkVault::Documentation,
        writable: false,
        layout: LayoutClass::Compact,
        keyboard_up: false,
        current: Some("Welcome.md"),
        sheet: Some(SurfaceId::VaultSwitcher),
        target: None,
        disabled: &[
            CommandId::FileNewNote,
            CommandId::FileNewFolder,
            CommandId::FileRename,
        ],
        marked: &[CommandId::VaultOpenDocumentation],
    },
];
