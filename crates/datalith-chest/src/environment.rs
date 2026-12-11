//! Process-wide settings the application gives the chest once, at startup.
//!
//! The chest does not know which application or release channel runs it. The application
//! declares the read-only chests it embeds and where per-channel caches live, by calling
//! [`init`] before opening a chest.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context as _, Result};

use crate::source::{self, EmbeddedChest};

/// What the application provides to every chest it opens.
#[derive(Clone, Copy)]
pub struct ChestEnvironment {
    /// Read-only chests embedded in the application binary, such as its documentation.
    pub embedded_chests: &'static [EmbeddedChest],
    /// Subdirectory of `.datalith` that keeps this channel's state apart from other channels,
    /// or `None` to use `.datalith` itself.
    pub channel_directory: Option<&'static str>,
    /// Returns the application data directory, which holds the caches of embedded chests.
    pub app_data_dir: fn() -> PathBuf,
}

static ENVIRONMENT: OnceLock<ChestEnvironment> = OnceLock::new();

/// Installs the application's environment on first use. Subsequent calls keep that environment.
pub fn init(environment: ChestEnvironment) {
    ENVIRONMENT.get_or_init(|| environment);
}

fn current() -> Option<&'static ChestEnvironment> {
    #[cfg(any(test, feature = "test-support"))]
    ENVIRONMENT.get_or_init(crate::testing::environment);
    ENVIRONMENT.get()
}

/// The embedded chests the application declared, or none before [`init`].
pub(crate) fn embedded_chests() -> &'static [EmbeddedChest] {
    current().map_or(&[], |environment| environment.embedded_chests)
}

/// Directory holding the catalog, search index and other state of the chest at `root`.
///
/// # Errors
///
/// Returns an error before [`init`], and for a path in the embedded namespace that matches no
/// embedded chest.
pub fn chest_dir(root: &Path) -> Result<PathBuf> {
    let environment = current().context("The chest environment is not initialized")?;
    chest_dir_with(
        root,
        environment.channel_directory,
        &(environment.app_data_dir)(),
    )
}

/// Directory holding the state of the chest at `root` for a given channel layout.
///
/// Directory chests keep it in `.datalith`, or in `.datalith/{channel_directory}`. Embedded
/// chests cannot be written to, so theirs lives in
/// `{app_data_dir}/immutable-vault-caches/{chest id}`.
///
/// # Errors
///
/// Returns an error for a path in the embedded namespace that is not the root of a declared
/// embedded chest.
pub fn chest_dir_with(
    root: &Path,
    channel_directory: Option<&str>,
    app_data_dir: &Path,
) -> Result<PathBuf> {
    if source::is_read_only(root) {
        let chest = source::embedded_chest(root)
            .filter(|chest| chest.root() == root)
            .context("Unknown immutable chest cache")?;
        // Folder name predates the chest rename; kept so existing caches are reused.
        return Ok(app_data_dir.join("immutable-vault-caches").join(chest.id()));
    }
    let directory = root.join(crate::DATALITH_DIR_NAME);
    Ok(match channel_directory {
        None => directory,
        Some(channel) => directory.join(channel),
    })
}
