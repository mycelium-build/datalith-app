//! The catalog's rows: where each command sits, the settings schema and the walk states.
//!
//! Each slice's `C` milestone adds its rows here; `UPDATE_GOLDEN=1 cargo test -p
//! datalith-native-core --test parity_catalog` then writes them into the manifest.

use super::{
    Availability, ChoiceSpec, CommandId, Placement, SettingId, SettingKind, SettingSpec,
    SettingValue, SettingsPageId, SurfaceId,
};
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
use super::{ScreenId, WalkSpec};
use crate::strings::TextId;
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
use crate::view::LayoutClass;

/// Every command's place. A command with none (and no shortcut) fails `parity_catalog_is_closed`.
pub const COMMAND_PLACEMENTS: &[Placement] = &[Placement {
    surface: SurfaceId::SidebarToolbar,
    group: 0,
    order: 0,
    command: CommandId::SettingsOpen,
}];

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

/// The parity walk's states, one per screen and surface at least (§12.7). Each slice's `C`
/// teaches `Action::ParityShow` to prepare its states on the bundled docs vault. Debug builds only.
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
pub const WALK: &[WalkSpec] = &[WalkSpec {
    key: "sidebar",
    screen: ScreenId::Sidebar,
    writable: true,
    layout: LayoutClass::Compact,
    keyboard_up: false,
    disabled: &[],
    marked: &[],
}];
