//! Platform capabilities (architecture §12.6): the only file that reads `PlatformKind`.
//!
//! A capability is a difference the OS imposes, never a feature one app has and the other lacks.
//! A catalog entry depends on the platform only through `Availability::Has(Capability)`, and
//! `parity_platform_is_only_a_capability` fails when another file reads `PlatformKind` or when a
//! capability one platform lacks is not on [`ASYMMETRIC`].

use crate::view::{AppConfig, PlatformKind};

flat_enum! {
    /// What a platform gives the app, each the same function reached by two mechanisms.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Capability {
        /// Security-scoped bookmark on iOS; SAF tree URI and `DocumentProvider` on Android.
        FolderAccess,
        /// The clip flow: share extension on iOS; `ACTION_SEND` to `ClipActivity` on Android.
        ShareIn,
        /// Activity view controller on iOS; the share intent chooser on Android.
        ShareOut,
        /// Safari view on iOS; Custom Tab or browser intent on Android.
        OpenUrl,
        /// URL scheme on iOS; intent filter on Android.
        DeepLink,
        /// `UIKeyCommand` with ⌘ on iOS; `onPreviewKeyEvent` with Ctrl on Android.
        Shortcuts,
        /// `UITextView.undoManager` on iOS; the core's stack on Android (§2.6).
        EditorUndo,
        /// The three generic font families: SF Pro, New York, SF Mono; the device's sans, serif
        /// and monospace.
        SystemFonts,
        /// `VoiceOver` on iOS; `TalkBack` on Android.
        Announce,
        /// The system Back button and gesture, Android only: iOS has no system Back.
        SystemBack,
    }
}

/// The capabilities one platform lacks, each approved by Luca. Adding one is a product decision.
pub const ASYMMETRIC: &[Capability] = &[Capability::SystemBack];

/// What the platform the core runs on gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// `None`: what both platforms give, for what both apps must show alike (the walk).
    platform: Option<PlatformKind>,
}

impl Capabilities {
    /// The capabilities of the platform in `config`.
    #[must_use]
    pub const fn of(config: &AppConfig) -> Self {
        Self::for_platform(config.platform)
    }

    #[must_use]
    pub const fn for_platform(platform: PlatformKind) -> Self {
        Self {
            platform: Some(platform),
        }
    }

    /// Only what both platforms give.
    pub const BOTH: Self = Self { platform: None };

    #[must_use]
    pub const fn has(self, capability: Capability) -> bool {
        let Some(platform) = self.platform else {
            return Self::for_platform(PlatformKind::Ios).has(capability)
                && Self::for_platform(PlatformKind::Android).has(capability);
        };
        match (capability, platform) {
            (Capability::SystemBack, PlatformKind::Ios) => false,
            (
                Capability::FolderAccess
                | Capability::ShareIn
                | Capability::ShareOut
                | Capability::OpenUrl
                | Capability::DeepLink
                | Capability::Shortcuts
                | Capability::EditorUndo
                | Capability::SystemFonts
                | Capability::Announce
                | Capability::SystemBack,
                PlatformKind::Ios | PlatformKind::Android,
            ) => true,
        }
    }
}

/// Who keeps the editor's undo history (§2.6): one owner per platform, the same keys on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UndoOwner {
    /// The widget's own undo manager (`UITextView.undoManager`): the core asks the shell to undo.
    Platform,
    /// The core's stack: Compose clears its history on every programmatic edit.
    Core,
}

impl Capabilities {
    /// Who keeps the editor's undo history on this platform. If Compose ships a public user-edit
    /// API, Android moves to `Platform` here and nowhere else.
    #[must_use]
    pub const fn undo_owner(self) -> UndoOwner {
        match self.platform {
            Some(PlatformKind::Ios) => UndoOwner::Platform,
            Some(PlatformKind::Android) | None => UndoOwner::Core,
        }
    }
}

/// Every platform, for the parity checks and the manifest.
pub const PLATFORMS: [PlatformKind; 2] = [PlatformKind::Ios, PlatformKind::Android];

/// The platform's name in `fixtures/parity/manifest.json`.
#[must_use]
pub const fn platform_name(platform: PlatformKind) -> &'static str {
    match platform {
        PlatformKind::Ios => "Ios",
        PlatformKind::Android => "Android",
    }
}
