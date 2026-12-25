//! The documentation vault, embedded in the app as on the desktop.

use std::path::PathBuf;
use std::sync::OnceLock;

use datalith_vault::environment::{self, VaultEnvironment};
use datalith_vault::source::{self, EmbeddedVault};

// Only the sample library and graph are common to both documentation vaults.
macro_rules! mobile_docs {
    ($($page:literal),*; $($example:literal),* $(,)?) => {
        &[
            $(($page, include_bytes!(concat!("docs/", $page)))),*,
            $(($example, include_bytes!(concat!("../../../docs/vault/", $example)))),*,
        ]
    };
}

const DOCS_FILES: &[(&str, &[u8])] = mobile_docs!(
    "Welcome.md",
    "Basics.md",
    "Search.md",
    "Settings.md",
    "formats/Markdown.md",
    "formats/Properties.md",
    "formats/TodoTxt.md",
    "formats/Bases.md",
    "Tour.todotxt";
    "Overview.base",
    "examples/bases/Library.base",
    "examples/bases/notes/covers/atomic-habits.png",
    "examples/bases/notes/covers/deep-work.png",
    "examples/bases/notes/covers/pragmatic-programmer.png",
    "examples/bases/notes/covers/slow-productivity.png",
    "examples/bases/notes/covers/thinking-in-systems.png",
    "examples/bases/notes/projects/Atomic Habits.md",
    "examples/bases/notes/projects/Deep Work.md",
    "examples/bases/notes/projects/Reading Queue.md",
    "examples/bases/notes/reading/Slow Productivity.md",
    "examples/bases/notes/reading/The Pragmatic Programmer.md",
    "examples/bases/notes/reading/Thinking in Systems.md",
);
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
