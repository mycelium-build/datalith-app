//! The records the shells receive and send (architecture §2.2–2.5).
//!
//! Every view-model record holds plain values only, so `UniFFI` generates them as Swift structs
//! that are `Equatable` and `Hashable` and as Kotlin data classes (§4.1). Each slice grows with
//! its milestone: F4 only carries what the runtime itself decides.

use crate::catalog::CommandId;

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
    LayoutChanged {
        class: LayoutClass,
    },
    SystemAppearanceChanged {
        dark: bool,
    },
    /// Any catalog `Item` the user triggered: a bar, a toolbar, a sheet row (§12.2).
    Command {
        id: CommandId,
    },
    /// Puts the core in a state of the parity walk (§12.7), by its key in `parity_walk()`. Debug
    /// builds only: the walk tests dispatch it, never the app.
    #[cfg(feature = "parity-walk")]
    ParityShow {
        step: String,
    },
}

/// Navigation chrome (§2.3). S1C adds the route, drawer, search, settings stack, sheet and toasts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ShellView {
    pub layout: LayoutClass,
    /// True from launch until the preferences are read, after `AppStarted`. Shells must not rely
    /// on ever seeing `true` (§2.3, §6): on a fast read the first full `Update` already says
    /// `false`, so a launch screen keyed on it may never show.
    pub loading: bool,
}

/// Resolved appearance (§2.3). S8C adds the colour tokens, fonts and tints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeView {
    pub dark: bool,
}

/// The health of `prefs.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PrefsStatus {
    #[default]
    Ok,
    /// The file exists but cannot be read (damaged, from a newer build, or an IO error). It is
    /// left untouched and nothing is written for the rest of the session: the app runs on
    /// defaults in memory until a recovery or a migration deals with the file.
    Unreadable { reason: String },
    /// The last write failed; the next change or pause tries again.
    WriteFailed { reason: String },
}

/// The app's lifecycle as the shell needs it (§6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LifecycleView {
    /// How many `AppPaused` the core handled whose writes are done (written or failed). It rises
    /// in an `Update` after each pause, even when there was nothing to write, so a shell that
    /// counts the pauses it dispatched holds its background-task assertion until this reaches
    /// its count.
    pub pauses_settled: u64,
    pub prefs: PrefsStatus,
}

/// A sparse snapshot: a slice is `Some` only when it changed since the last update delivered.
/// The first update, sent once `AppStarted` was handled, and `App::snapshot` fill every slice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Update {
    pub shell: Option<ShellView>,
    pub theme: Option<ThemeView>,
    pub lifecycle: Option<LifecycleView>,
}

impl Update {
    /// Whether no slice changed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shell.is_none() && self.theme.is_none() && self.lifecycle.is_none()
    }

    /// Lays `newer` over `self`, slice by slice, as a shell's store does.
    pub fn apply(&mut self, newer: Self) {
        let Self {
            shell,
            theme,
            lifecycle,
        } = newer;
        if shell.is_some() {
            self.shell = shell;
        }
        if theme.is_some() {
            self.theme = theme;
        }
        if lifecycle.is_some() {
            self.lifecycle = lifecycle;
        }
    }
}

listed_enum! {
/// What only the host UI can do (§2.5). The core never waits for an effect; an answer comes back
/// as an action. A closed kind: each shell routes every variant in its `Parity/Effect` file.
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
}
