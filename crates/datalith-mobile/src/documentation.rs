//! The documentation vault, embedded in the app as on the desktop.

use std::path::PathBuf;
use std::sync::OnceLock;

use datalith_vault::environment::{self, VaultEnvironment};
use datalith_vault::source::{self, EmbeddedVault};

include!(concat!(env!("OUT_DIR"), "/docs_vault.rs"));
pub const DOCUMENTATION: EmbeddedVault =
    EmbeddedVault::new("documentation", "Datalith Documentation", DOCS_FILES);
/// The note the documentation opens on, as on the desktop's first launch.
const WELCOME_NOTE: &str = "Welcome.md";

pub static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called by each app at launch, before anything else, with the directory of its own data.
#[uniffi::export]
pub fn start(data_dir: String) {
    DATA_DIR.get_or_init(|| PathBuf::from(data_dir));
    crate::operations::backups::migrate_all();
    environment::init(VaultEnvironment {
        embedded_vaults: &[DOCUMENTATION],
        channel_directory: None,
        app_data_dir: || DATA_DIR.get().cloned().unwrap_or_default(),
    });
}

/// A note to read: the name of its vault and its text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Note {
    pub vault: String,
    pub text: String,
}

/// Opens the documentation on its welcome note. A note that cannot be read shows why instead.
#[uniffi::export]
#[must_use]
pub fn open_documentation() -> Note {
    let path = DOCUMENTATION.root().join(WELCOME_NOTE);
    Note {
        vault: DOCUMENTATION.name().to_owned(),
        text: source::read_to_string(&path).unwrap_or_else(|error| error.to_string()),
    }
}

/// Relative file names in the bundled, immutable vault.
#[uniffi::export]
#[must_use]
pub fn documentation_paths() -> Vec<String> {
    DOCS_FILES
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

/// Reads only a named member of the embedded vault, never an arbitrary path.
#[uniffi::export]
#[must_use]
pub fn documentation_file(name: &str) -> Option<String> {
    let (_, bytes) = DOCS_FILES.iter().find(|(path, _)| *path == name)?;
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}
