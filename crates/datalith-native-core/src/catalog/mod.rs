//! The parity catalog (architecture §12.2–12.6): every function the apps offer, where it sits,
//! every setting and every screen, as plain data both shells draw from.
//!
//! The shells hold no list of their own. A command, a setting or a row added here appears on both
//! apps with no shell change; a new variant of a closed kind ([`CLOSED_KINDS`]) fails both app
//! builds until both registries draw it. `fixtures/parity/manifest.json` is [`manifest`], written
//! by `parity_manifest_is_current`, so every change to what the apps offer is one diff in review.
//!
//! Each slice's `C` milestone adds its entries; F5 lays the types and the first entries.

pub mod capabilities;
mod table;

use serde_json::{Value, json};

pub use capabilities::{ASYMMETRIC, Capabilities, Capability};
pub use table::{COMMAND_PLACEMENTS, SETTINGS, WALK};

use crate::IconId;
use crate::macros::Variants;
use crate::strings::{self, TextId};
use crate::view::{Effect, LayoutClass};

flat_enum! {
    /// A function the user can trigger, from any surface: a bar, a toolbar, a sheet row, a
    /// settings row or a shortcut. Shells pass it back in `Action::Command` without looking at it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum CommandId {
        SettingsOpen,
    }
}

flat_enum! {
    /// A place that holds entries. Each shell's surface host draws every one (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SurfaceId {
        /// The toolbar of the sidebar: file and vault actions and Settings (handbook).
        SidebarToolbar,
    }
}

flat_enum! {
    /// How a surface holds its entries, which sets how an `Item` is drawn there (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SurfaceKind {
        /// A toolbar, the bottom bar or the keyboard bar: glyphs keep a fixed size, as system bar
        /// buttons do.
        Bar,
        /// Rows of a sheet or a menu: glyphs follow the system text size.
        ActionList,
        /// A form inside a sheet: glyphs follow the system text size.
        Form,
        /// A settings page: glyphs follow the system text size.
        SettingsPage,
    }
}

flat_enum! {
    /// A screen. Each shell's screen host draws every one (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum ScreenId {
        /// The file tree, as a drawer or docked.
        Sidebar,
    }
}

flat_enum! {
    /// A setting of the schema (§12.4).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum SettingId {
        GeneralOpenMode,
    }
}

flat_enum! {
    /// A page of Settings.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum SettingsPageId {
        Root,
    }
}

flat_enum! {
    /// The text a font family setting applies to.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum FontRole {
        Interface,
        Reading,
        Headings,
        Code,
    }
}

/// The kinds each shell handles in one exhaustive `switch` or `when`.
///
/// Each lives in its registry folder (`apps/native-ios/Datalith/Parity/<Kind>.swift`,
/// `…/parity/<Kind>.kt`), which names every variant. Slices add `SheetView`, `DocumentBody`, `BaseBody`,
/// `SettingControl`, `SpanRole` and `ToastKind` as they define them.
pub const CLOSED_KINDS: &[ClosedKind] = &[
    ClosedKind::of::<Effect>(),
    ClosedKind::of::<SurfaceId>(),
    ClosedKind::of::<SurfaceKind>(),
    ClosedKind::of::<ScreenId>(),
];

/// The generic renderers each registry folder also holds, besides one file per closed kind.
pub const GENERIC_RENDERERS: &[&str] = &["Item"];

/// A closed kind as the parity checks see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedKind {
    pub name: &'static str,
    pub variants: &'static [&'static str],
    pub flat: bool,
}

impl ClosedKind {
    #[must_use]
    pub const fn of<T: Variants>() -> Self {
        Self {
            name: T::NAME,
            variants: T::VARIANTS,
            flat: T::FLAT,
        }
    }
}

/// When an entry is offered. It can never name a platform, only a [`Capability`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Always,
    /// The vault can be written.
    Writable,
    Layout(LayoutClass),
    On(ScreenId),
    KeyboardUp,
    Has(Capability),
    All(&'static [Self]),
    Any(&'static [Self]),
}

/// What an [`Availability`] is evaluated against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub capabilities: Capabilities,
    pub writable: bool,
    pub layout: LayoutClass,
    pub screen: Option<ScreenId>,
    pub keyboard_up: bool,
}

impl Availability {
    #[must_use]
    pub fn holds(self, context: &Context) -> bool {
        match self {
            Self::Always => true,
            Self::Writable => context.writable,
            Self::Layout(layout) => context.layout == layout,
            Self::On(screen) => context.screen == Some(screen),
            Self::KeyboardUp => context.keyboard_up,
            Self::Has(capability) => context.capabilities.has(capability),
            Self::All(all) => all.iter().all(|each| each.holds(context)),
            Self::Any(any) => any.iter().any(|each| each.holds(context)),
        }
    }

    /// The capabilities this expression names.
    #[must_use]
    pub fn capabilities(self) -> Vec<Capability> {
        match self {
            Self::Has(capability) => vec![capability],
            Self::All(each) | Self::Any(each) => {
                each.iter().flat_map(|each| each.capabilities()).collect()
            }
            Self::Always | Self::Writable | Self::Layout(_) | Self::On(_) | Self::KeyboardUp => {
                Vec::new()
            }
        }
    }

    fn to_json(self) -> Value {
        match self {
            Self::Always => json!("Always"),
            Self::Writable => json!("Writable"),
            Self::Layout(layout) => json!({ "Layout": layout_name(layout) }),
            Self::On(screen) => json!({ "On": screen.name() }),
            Self::KeyboardUp => json!("KeyboardUp"),
            Self::Has(capability) => json!({ "Has": capability.name() }),
            Self::All(all) => {
                json!({ "All": all.iter().map(|each| each.to_json()).collect::<Vec<_>>() })
            }
            Self::Any(any) => {
                json!({ "Any": any.iter().map(|each| each.to_json()).collect::<Vec<_>>() })
            }
        }
    }
}

const fn layout_name(layout: LayoutClass) -> &'static str {
    match layout {
        LayoutClass::Compact => "Compact",
        LayoutClass::Wide => "Wide",
    }
}

/// A command's fixed fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable: never reused, and renamed only with a migration of `prefs.json` and the walk
    /// reports. The shells set it as the accessibility identifier or test tag.
    pub key: &'static str,
    pub label: TextId,
    pub icon: IconId,
    pub availability: Availability,
    /// The key of its hardware shortcut, without the modifier, which is the platform's.
    pub shortcut: Option<&'static str>,
}

impl CommandId {
    #[must_use]
    pub const fn spec(self) -> CommandSpec {
        match self {
            Self::SettingsOpen => CommandSpec {
                key: "settings.open",
                label: TextId::CommandSettingsOpen,
                // The desktop's gear (architecture §11).
                icon: IconId::Gear,
                availability: Availability::Always,
                shortcut: None,
            },
        }
    }
}

impl SurfaceId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SidebarToolbar => "sidebar.toolbar",
        }
    }

    #[must_use]
    pub const fn kind(self) -> SurfaceKind {
        match self {
            Self::SidebarToolbar => SurfaceKind::Bar,
        }
    }
}

/// How a screen's title is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleRule {
    Text(TextId),
    /// The open vault's name.
    VaultName,
    /// The open document's title.
    DocumentTitle,
}

impl TitleRule {
    fn to_json(self) -> Value {
        match self {
            Self::Text(text) => json!({ "Text": text.key() }),
            Self::VaultName => json!("VaultName"),
            Self::DocumentTitle => json!("DocumentTitle"),
        }
    }
}

impl ScreenId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sidebar => "sidebar",
        }
    }

    #[must_use]
    pub const fn title(self) -> TitleRule {
        match self {
            Self::Sidebar => TitleRule::VaultName,
        }
    }

    /// The surfaces the screen shows, which each shell draws on it.
    #[must_use]
    pub const fn surfaces(self) -> &'static [SurfaceId] {
        match self {
            Self::Sidebar => &[SurfaceId::SidebarToolbar],
        }
    }
}

impl SettingsPageId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Root => "root",
        }
    }

    #[must_use]
    pub const fn title(self) -> TextId {
        match self {
            Self::Root => TextId::SettingsRootTitle,
        }
    }
}

/// Where a command sits: the information architecture (§12.3). The shells keep the groups
/// together and the order inside each group, and leave nothing out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub surface: SurfaceId,
    pub group: u8,
    pub order: u16,
    pub command: CommandId,
}

/// One value of a `Choice` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceSpec {
    /// Stored in `prefs.json`.
    pub key: &'static str,
    pub label: TextId,
}

/// How a setting is shown and changed. A new kind is a new `SettingControl` variant (S8C), which
/// both shells must draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    /// A picker or a segmented control, as the shell chooses.
    Choice {
        options: &'static [ChoiceSpec],
    },
    Navigate {
        page: SettingsPageId,
    },
    /// Opens outside the app.
    Link {
        url: &'static str,
    },
    /// A value, such as the version.
    Info {
        copyable: bool,
    },
    /// A row that triggers a catalog command.
    Run {
        command: CommandId,
    },
    ThemeGallery,
    FontFamily {
        role: FontRole,
    },
    LicenceList,
}

/// A setting's stored value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingValue {
    /// For kinds that store nothing: navigation, links, information, commands, lists.
    None,
    /// The key of one of a `Choice`'s options.
    Choice(&'static str),
}

/// A setting (§12.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingSpec {
    pub id: SettingId,
    /// Also its key in `prefs.json`.
    pub key: &'static str,
    pub page: SettingsPageId,
    pub group: Option<TextId>,
    pub order: u16,
    pub label: TextId,
    pub kind: SettingKind,
    pub default: SettingValue,
    pub availability: Availability,
}

impl SettingKind {
    fn to_json(self) -> Value {
        match self {
            Self::Choice { options } => json!({ "Choice": options
                .iter()
                .map(|option| json!({ "key": option.key, "label": option.label.key() }))
                .collect::<Vec<_>>() }),
            Self::Navigate { page } => json!({ "Navigate": page.key() }),
            Self::Link { url } => json!({ "Link": url }),
            Self::Info { copyable } => json!({ "Info": { "copyable": copyable } }),
            Self::Run { command } => json!({ "Run": command.spec().key }),
            Self::ThemeGallery => json!("ThemeGallery"),
            Self::FontFamily { role } => json!({ "FontFamily": role.name() }),
            Self::LicenceList => json!("LicenceList"),
        }
    }
}

impl SettingValue {
    fn to_json(self) -> Value {
        match self {
            Self::None => Value::Null,
            Self::Choice(key) => json!(key),
        }
    }
}

/// A state of the parity walk: what both apps must show once the core is put in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkSpec {
    pub key: &'static str,
    pub screen: ScreenId,
    pub writable: bool,
    pub layout: LayoutClass,
    pub keyboard_up: bool,
}

impl WalkSpec {
    /// The context the step's entries are evaluated in, with only what both platforms give.
    #[must_use]
    pub const fn context(&self) -> Context {
        Context {
            capabilities: Capabilities::BOTH,
            writable: self.writable,
            layout: self.layout,
            screen: Some(self.screen),
            keyboard_up: self.keyboard_up,
        }
    }

    /// The keys both apps must expose in this step, surface by surface, in catalog order.
    #[must_use]
    pub fn keys(&self) -> Vec<&'static str> {
        let context = self.context();
        self.screen
            .surfaces()
            .iter()
            .flat_map(|surface| placements(*surface))
            .filter(|placement| placement.command.spec().availability.holds(&context))
            .map(|placement| placement.command.spec().key)
            .collect()
    }
}

/// A surface's placements, in catalog order: by group, then by order.
#[must_use]
pub fn placements(surface: SurfaceId) -> Vec<Placement> {
    let mut rows: Vec<Placement> = COMMAND_PLACEMENTS
        .iter()
        .filter(|placement| placement.surface == surface)
        .copied()
        .collect();
    rows.sort_by_key(|placement| (placement.group, placement.order));
    rows
}

/// Anything the user can trigger from a list: a bar, a toolbar, the keyboard bar, a sheet row
/// (§2.3). The shell draws it with its generic `Item` renderer and sends `Action::Command`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Item {
    /// The command's stable key: the accessibility identifier or test tag.
    pub key: String,
    pub command: CommandId,
    pub icon: IconId,
    pub label: String,
    /// Greyed, never hidden: a shell never filters.
    pub enabled: bool,
    /// The accent dot of an active filter.
    pub marked: bool,
    /// The group of the surface it belongs to: the shell keeps a group together and may draw a
    /// separator between groups.
    pub group: u8,
}

/// The items of `surface` in `context`: its placements whose availability holds, in catalog order.
///
/// They come enabled and unmarked. A view model starts from these and sets `enabled` and `marked`;
/// there is no second list of what a surface holds.
#[must_use]
pub fn items(surface: SurfaceId, context: &Context, locale: &str) -> Vec<Item> {
    placements(surface)
        .into_iter()
        .filter(|placement| placement.command.spec().availability.holds(context))
        .map(|placement| {
            let spec = placement.command.spec();
            Item {
                key: spec.key.to_owned(),
                command: placement.command,
                icon: spec.icon,
                label: strings::text(spec.label, locale).to_owned(),
                enabled: true,
                marked: false,
                group: placement.group,
            }
        })
        .collect()
}

/// A surface as a view model carries it: the shell's surface host draws it where the screen puts it,
/// and its kind sets how each `Item` is drawn there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SurfaceView {
    pub surface: SurfaceId,
    pub kind: SurfaceKind,
    pub items: Vec<Item>,
}

/// The view of `surface` in `context`: its [`items`].
#[must_use]
pub fn surface_view(surface: SurfaceId, context: &Context, locale: &str) -> SurfaceView {
    SurfaceView {
        surface,
        kind: surface.kind(),
        items: items(surface, context, locale),
    }
}

/// A command as the shells see the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CommandEntry {
    pub id: CommandId,
    pub key: String,
    pub label: String,
    pub icon: IconId,
    pub shortcut: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SurfaceEntry {
    pub id: SurfaceId,
    pub key: String,
    pub kind: SurfaceKind,
    /// Its commands, in catalog order.
    pub commands: Vec<CommandId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ScreenEntry {
    pub id: ScreenId,
    pub key: String,
    pub surfaces: Vec<SurfaceId>,
}

/// A step of the parity walk: the shell's walk test dispatches `Action::ParityShow { step: key }`
/// and reports the identifiers it finds on screen, which must be `keys`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct WalkStep {
    pub key: String,
    pub screen: ScreenId,
    pub keys: Vec<String>,
}

/// The catalog as the shells get it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Catalog {
    pub commands: Vec<CommandEntry>,
    pub surfaces: Vec<SurfaceEntry>,
    pub screens: Vec<ScreenEntry>,
    pub walk: Vec<WalkStep>,
}

/// The catalog, with labels in the language of `locale` (English when it has no table).
#[must_use]
pub fn build(locale: &str) -> Catalog {
    Catalog {
        commands: CommandId::ALL
            .iter()
            .map(|id| {
                let spec = id.spec();
                CommandEntry {
                    id: *id,
                    key: spec.key.to_owned(),
                    label: strings::text(spec.label, locale).to_owned(),
                    icon: spec.icon,
                    shortcut: spec.shortcut.map(str::to_owned),
                }
            })
            .collect(),
        surfaces: SurfaceId::ALL
            .iter()
            .map(|id| SurfaceEntry {
                id: *id,
                key: id.key().to_owned(),
                kind: id.kind(),
                commands: placements(*id)
                    .iter()
                    .map(|placement| placement.command)
                    .collect(),
            })
            .collect(),
        screens: ScreenId::ALL
            .iter()
            .map(|id| ScreenEntry {
                id: *id,
                key: id.key().to_owned(),
                surfaces: id.surfaces().to_vec(),
            })
            .collect(),
        walk: WALK
            .iter()
            .map(|step| WalkStep {
                key: step.key.to_owned(),
                screen: step.screen,
                keys: step.keys().into_iter().map(str::to_owned).collect(),
            })
            .collect(),
    }
}

/// `fixtures/parity/manifest.json`: the whole catalog, English labels resolved, and the icon list
/// `tools/mobile-assets` generates the apps' resources from.
#[must_use]
pub fn manifest() -> Value {
    canonical(manifest_unsorted())
}

/// `value` with every object's keys in sorted order, whether or not a crate of the build turns on
/// `serde_json`'s `preserve_order`: the committed manifest is the same from every build.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<String, Value> = map.into_iter().collect();
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(key, value)| (key, canonical(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

fn manifest_unsorted() -> Value {
    let commands: Vec<Value> = CommandId::ALL
        .iter()
        .map(|id| {
            let spec = id.spec();
            json!({
                "id": id.name(),
                "key": spec.key,
                "label": strings::text(spec.label, strings::FALLBACK),
                "icon": spec.icon.name(),
                "availability": spec.availability.to_json(),
                "shortcut": spec.shortcut,
            })
        })
        .collect();
    let (settings, settings_pages) = manifest_settings();
    let surfaces: Vec<Value> = SurfaceId::ALL
        .iter()
        .map(|id| {
            let placements: Vec<Value> = placements(*id)
                .iter()
                .map(|placement| {
                    json!({
                        "group": placement.group,
                        "order": placement.order,
                        "command": placement.command.name(),
                    })
                })
                .collect();
            json!({
                "id": id.name(),
                "key": id.key(),
                "kind": id.kind().name(),
                "placements": placements,
            })
        })
        .collect();
    let screens: Vec<Value> = ScreenId::ALL
        .iter()
        .map(|id| {
            json!({
                "id": id.name(),
                "key": id.key(),
                "title": id.title().to_json(),
                "surfaces": id.surfaces().iter().map(|surface| surface.name()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let closed_kinds: serde_json::Map<String, Value> = CLOSED_KINDS
        .iter()
        .map(|kind| (kind.name.to_owned(), json!(kind.variants)))
        .collect();
    let capabilities: serde_json::Map<String, Value> = capabilities::PLATFORMS
        .iter()
        .map(|platform| {
            let has: Vec<&str> = Capability::ALL
                .iter()
                .filter(|capability| Capabilities::for_platform(*platform).has(**capability))
                .map(|capability| capability.name())
                .collect();
            (
                capabilities::platform_name(*platform).to_owned(),
                json!(has),
            )
        })
        .collect();
    let walk = manifest_walk();
    let strings: serde_json::Map<String, Value> = TextId::ALL
        .iter()
        .map(|id| {
            (
                id.key().to_owned(),
                json!(strings::text(*id, strings::FALLBACK)),
            )
        })
        .collect();
    let icons: Vec<Value> = IconId::ALL
        .iter()
        .map(|icon| json!({ "id": icon.name(), "stem": icon.stem() }))
        .collect();
    json!({
        "capabilities": capabilities,
        "closed_kinds": closed_kinds,
        "commands": commands,
        "icons": icons,
        "screens": screens,
        "settings": settings,
        "settings_pages": settings_pages,
        "strings": strings,
        "surfaces": surfaces,
        "walk": walk,
    })
}

/// The settings schema and its pages, as the manifest records them.
fn manifest_settings() -> (Vec<Value>, Vec<Value>) {
    let settings = SETTINGS
        .iter()
        .map(|setting| {
            json!({
                "id": setting.id.name(),
                "key": setting.key,
                "page": setting.page.key(),
                "group": setting.group.map(TextId::key),
                "order": setting.order,
                "label": setting.label.key(),
                "kind": setting.kind.to_json(),
                "default": setting.default.to_json(),
                "availability": setting.availability.to_json(),
            })
        })
        .collect();
    let pages = SettingsPageId::ALL
        .iter()
        .map(|page| json!({ "key": page.key(), "title": page.title().key() }))
        .collect();
    (settings, pages)
}

/// The walk steps, as the manifest records them.
fn manifest_walk() -> Vec<Value> {
    WALK.iter()
        .map(|step| {
            json!({
                "key": step.key,
                "screen": step.screen.name(),
                "writable": step.writable,
                "layout": layout_name(step.layout),
                "keyboard_up": step.keyboard_up,
                "keys": step.keys(),
            })
        })
        .collect()
}
