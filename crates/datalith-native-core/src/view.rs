//! The records the shells receive and send (architecture §2.2–2.5).
//!
//! Every view-model record holds plain values only, so `UniFFI` generates them as Swift structs
//! that are `Equatable` and `Hashable` and as Kotlin data classes (§4.1). Each slice grows with
//! its milestone: F4 only carries what the runtime itself decides.

/// The host the core runs in. Read in one place only, to derive capabilities (§12.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PlatformKind {
    Ios,
    Android,
}

/// The width class of the window: the core knows this and nothing in points or pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum LayoutClass {
    #[default]
    Compact,
    Wide,
}

/// What the shell knows at launch.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct AppConfig {
    /// `prefs.json` and drafts. On iOS, the App Group container.
    pub data_dir: String,
    /// The catalog and the search index.
    pub cache_dir: String,
    pub platform: PlatformKind,
    pub layout: LayoutClass,
    pub system_dark: bool,
    /// BCP 47, from the OS; picks the string table (§12.5).
    pub locale: String,
}

/// Every user intent and system event a shell reports (§2.4). Slices add their variants.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Action {
    AppStarted,
    AppPaused,
    AppResumed,
    LayoutChanged { class: LayoutClass },
    SystemAppearanceChanged { dark: bool },
}

/// Which screen the content area shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Route {
    /// No vault is open yet.
    #[default]
    NoVault,
}

/// Navigation chrome (§2.3). S1C adds the drawer, search, settings stack, sheet and toasts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ShellView {
    pub route: Route,
    pub layout: LayoutClass,
    /// True from launch until the preferences are read, after `AppStarted`.
    pub loading: bool,
}

/// Resolved appearance (§2.3). S8C adds the colour tokens, fonts and tints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeView {
    pub dark: bool,
}

/// A sparse snapshot: a slice is `Some` only when it changed since the last update delivered.
/// `App::snapshot` fills every slice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Update {
    pub shell: Option<ShellView>,
    pub theme: Option<ThemeView>,
}

impl Update {
    /// Whether no slice changed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shell.is_none() && self.theme.is_none()
    }

    /// Lays `newer` over `self`, slice by slice, as a shell's store does.
    pub const fn apply(&mut self, newer: Self) {
        let Self { shell, theme } = newer;
        if shell.is_some() {
            self.shell = shell;
        }
        if theme.is_some() {
            self.theme = theme;
        }
    }
}

/// What only the host UI can do (§2.5). The core never waits for an effect; an answer comes back
/// as an action.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Effect {
    /// The system folder picker; answered by a vault pick.
    PickFolder,
    /// The system file picker for a theme file; answered with its bytes.
    PickThemeFile,
    /// The system share sheet.
    Share {
        title: String,
        text: String,
        file: Option<String>,
    },
    CopyText {
        text: String,
    },
    OpenUrl {
        url: String,
        in_app: bool,
    },
    FocusEditor {
        keyboard: bool,
    },
    DismissKeyboard,
    /// A `VoiceOver` or `TalkBack` announcement.
    Announce {
        text: String,
    },
    /// Android `moveTaskToBack(true)`; unused on iOS.
    LeaveApp,
}
