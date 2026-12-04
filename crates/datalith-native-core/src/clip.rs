//! Share-in (capability `ShareIn`, §11 decision 15): the Android flow (a destination row, the last
//! folder remembered, `source:` and `created:`) with the desktop Clipper's note format
//! (`datalith_vault::clip`).
//!
//! The share-in surfaces (the iOS share extension, Android `ClipActivity`) run outside the app's
//! core: these functions need no `App`. The vaults they offer are the core's recent vaults, read
//! from `prefs.json`; the last destination is kept beside it in `clip.json`, which only these
//! functions write, so a share never races the app's own writes of `prefs.json`.

use std::path::Path;

use datalith_vault::clip;
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, UtcOffset};

use crate::platform::VaultAccess;
use crate::strings::{self, TextId};

/// The file beside `prefs.json` that keeps the last clip destination.
const DESTINATION_FILE: &str = "clip.json";

/// The file beside `prefs.json` that keeps the app's appearance for the share-in surface: the
/// core writes it when its theme changes, so the iOS extension draws in the app's colours even
/// while the app is suspended.
const THEME_FILE: &str = "clip-theme.json";

/// The app's appearance, as the share-in surface needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ClipTheme {
    /// The background colour, RGBA.
    pub background: u32,
    pub dark: bool,
    /// The appearance follows the system's; otherwise `dark` is forced.
    pub follows_system: bool,
}

/// Writes `theme`'s colours for the share-in surface (the core thread, on a theme change).
pub fn remember_theme(data_dir: &Path, theme: &crate::settings::ThemeView) {
    let theme = ClipTheme {
        background: theme.colors.background,
        dark: theme.dark,
        follows_system: theme.follows_system,
    };
    if let Ok(bytes) = serde_json::to_vec(&theme) {
        write_atomic(data_dir, THEME_FILE, &bytes);
    }
}

/// Writes `name` in `data_dir` at once: a share and the app never read half a file.
fn write_atomic(data_dir: &Path, name: &str, bytes: &[u8]) {
    if std::fs::create_dir_all(data_dir).is_err() {
        return;
    }
    if let Ok(mut file) = tempfile::NamedTempFile::new_in(data_dir) {
        use std::io::Write as _;
        if file.write_all(bytes).is_ok() {
            let _ = file.persist(data_dir.join(name));
        }
    }
}

/// What another app shared.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SharedInput {
    pub text: String,
    /// The share's subject, or the page's title.
    pub subject: Option<String>,
    /// The page's address, when the sharing app gives it apart from the text.
    pub url: Option<String>,
    pub author: String,
    pub description: String,
    pub image: String,
}

/// A clip ready to show and save: `title` is the field's first text.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipDraft {
    pub title: String,
    /// The note's body, also shown as the clip's preview.
    pub body: String,
    pub source: Option<String>,
    pub author: String,
    pub description: String,
    pub image: String,
    pub created: String,
}

/// A vault a clip can go to: a recent vault of the app.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipVault {
    pub grant: String,
    pub name: String,
}

/// Where the share-in flow starts: the recent vaults, and the destination chosen last (else the
/// vault open in the app, at its root).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipStart {
    pub vaults: Vec<ClipVault>,
    pub grant: Option<String>,
    pub folder: String,
    /// The app's appearance when it last ran.
    pub theme: Option<ClipTheme>,
}

/// A clip that could not be saved: `reason` is shown in the sheet.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum ClipError {
    Failed { reason: String },
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ClipError {}

fn failed(reason: impl std::fmt::Display) -> ClipError {
    ClipError::Failed {
        reason: reason.to_string(),
    }
}

/// The words of the share-in surfaces, which draw their own controls (a documented exception,
/// `scripts/mobile/parity-allow.toml`), for the destination `vault` and `folder`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipView {
    /// The sheet's title.
    pub title: String,
    /// The title field's label.
    pub name_label: String,
    /// The destination row: "Save to Vault › Folder".
    pub destination: String,
    /// The folder list's label and the root's name in it.
    pub folder_label: String,
    pub root: String,
    pub vault_label: String,
    /// A new folder's field and its confirmation.
    pub new_folder: String,
    pub use_folder: String,
    pub save: String,
    /// The button that leaves without saving.
    pub cancel: String,
    /// No vault can receive a clip: what to do, and the button that opens the app.
    pub no_vault: String,
    pub open_app: String,
    /// After a save: "Saved to Vault", and the button that opens the note.
    pub saved: String,
    pub open: String,
    /// The vault menu's button: the chosen vault and a chevron.
    pub vault_menu: String,
}

/// The share-in surfaces' words (see [`ClipView`]).
#[uniffi::export]
#[must_use]
pub fn clip_view(locale: &str, vault: &str, folder: &str) -> ClipView {
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let root = text(TextId::ClipRoot);
    let place = if folder.is_empty() {
        root.as_str()
    } else {
        folder
    };
    ClipView {
        title: text(TextId::ClipTitle),
        name_label: text(TextId::ClipNameLabel),
        destination: strings::format(
            TextId::ClipDestination,
            locale,
            &[("vault", vault), ("folder", place)],
        ),
        folder_label: text(TextId::ClipFolderLabel),
        root: root.clone(),
        vault_label: text(TextId::ClipVaultLabel),
        new_folder: text(TextId::ClipNewFolder),
        use_folder: text(TextId::ClipUseFolder),
        save: text(TextId::ClipSave),
        cancel: text(TextId::ClipCancel),
        no_vault: text(TextId::ClipNoVault),
        open_app: text(TextId::ClipOpenApp),
        saved: strings::format(TextId::ClipSaved, locale, &[("vault", vault)]),
        open: text(TextId::ClipOpen),
        vault_menu: strings::format(TextId::ClipVaultMenu, locale, &[("vault", vault)]),
    }
}

/// The clip of `shared`, made at `unix_ms` (milliseconds since 1970, UTC) on a device whose local
/// time is `utc_offset_minutes` ahead of UTC.
#[uniffi::export]
#[must_use]
pub fn clip_draft(shared: SharedInput, unix_ms: i64, utc_offset_minutes: i32) -> ClipDraft {
    let now =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(unix_ms).saturating_mul(1_000_000))
            .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let offset = UtcOffset::from_whole_seconds(utc_offset_minutes.saturating_mul(60))
        .unwrap_or(UtcOffset::UTC);
    let made = clip::clip(
        &clip::Shared {
            text: shared.text,
            subject: shared.subject,
            url: shared.url,
            author: shared.author,
            description: shared.description,
            image: shared.image,
        },
        now.to_offset(offset),
    );
    ClipDraft {
        title: made.title,
        body: made.body,
        source: made.source,
        author: made.author,
        description: made.description,
        image: made.image,
        created: made.created,
    }
}

/// The folders of the vault `access` reaches, the root (`""`) first.
///
/// # Errors
/// The vault cannot be reached.
#[uniffi::export]
pub fn clip_folders(access: VaultAccess) -> Result<Vec<String>, ClipError> {
    let (root, _mount) = crate::vault::mount_access(access).map_err(failed)?;
    Ok(clip::folders(&root))
}

/// Saves `draft` as a note named `title` in `folder` of the vault `access` reaches, never over
/// another note. Returns its vault-relative path, for a `datalith://open` link.
///
/// # Errors
/// The title or folder is refused, or the vault cannot be written.
#[uniffi::export]
pub fn clip_save(
    access: VaultAccess,
    folder: &str,
    title: &str,
    draft: ClipDraft,
) -> Result<String, ClipError> {
    let (root, _mount) = crate::vault::mount_access(access).map_err(failed)?;
    let made = clip::Clip {
        title: draft.title,
        body: draft.body,
        source: draft.source,
        author: draft.author,
        description: draft.description,
        image: draft.image,
        created: draft.created,
    };
    clip::save(&root, folder, title, &made).map_err(failed)
}

#[derive(Default, Serialize, Deserialize)]
struct Destination {
    grant: String,
    folder: String,
}

/// The vaults a clip can go to and where the last one went, from `data_dir` (the core's
/// `AppConfig::data_dir`).
#[uniffi::export]
#[must_use]
pub fn clip_start(data_dir: &str) -> ClipStart {
    let data_dir = Path::new(data_dir);
    let prefs = crate::prefs::load(data_dir).ok().flatten();
    let vaults: Vec<ClipVault> = prefs.as_ref().map_or_else(Vec::new, |prefs| {
        prefs
            .recent_vaults
            .iter()
            .map(|recent| ClipVault {
                grant: recent.grant.clone(),
                name: recent.name.clone(),
            })
            .collect()
    });
    let last: Option<Destination> = std::fs::read(data_dir.join(DESTINATION_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let open = prefs
        .as_ref()
        .and_then(|prefs| prefs.open_vault.as_ref())
        .and_then(|open| open.grant().map(str::to_owned));
    let theme: Option<ClipTheme> = std::fs::read(data_dir.join(THEME_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    match last.filter(|last| vaults.iter().any(|vault| vault.grant == last.grant)) {
        Some(last) => ClipStart {
            vaults,
            grant: Some(last.grant),
            folder: last.folder,
            theme,
        },
        None => ClipStart {
            grant: open
                .filter(|open| vaults.iter().any(|vault| &vault.grant == open))
                .or_else(|| vaults.first().map(|vault| vault.grant.clone())),
            vaults,
            folder: String::new(),
            theme,
        },
    }
}

/// Remembers where a clip was saved, for the next share.
#[uniffi::export]
pub fn clip_remember(data_dir: &str, grant: &str, folder: &str) {
    let destination = Destination {
        grant: grant.to_owned(),
        folder: folder.to_owned(),
    };
    let Ok(bytes) = serde_json::to_vec(&destination) else {
        return;
    };
    // Atomic, as prefs.json: a share and the next one never read half a file.
    write_atomic(Path::new(data_dir), DESTINATION_FILE, &bytes);
}
