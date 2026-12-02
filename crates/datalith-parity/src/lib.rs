//! Desktop parity harness for Datalith Native (architecture §7).
//!
//! The tests of this crate open the fixture vault (`docs/vault` overlaid with
//! `fixtures/parity/vault-extra`) through the code path the desktop uses, build a plain JSON
//! value and compare it with the committed golden in `fixtures/parity/golden/<name>.json`.
//! `UPDATE_GOLDEN=1 cargo test -p datalith-parity` rewrites the goldens instead.
//!
//! `datalith-native-core` reads the same files and asserts that its view models match them, so
//! a desktop change that moves a value fails here first, and the native core next.

pub mod desktop;
pub mod golden;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use datalith_core::file_types::registered_file_types;
use datalith_vault::VaultCatalog;

/// A copy of a fixture vault, opened as the desktop opens a vault, and indexed.
pub struct FixtureVault {
    pub root: PathBuf,
    pub catalog: VaultCatalog,
    _dir: tempfile::TempDir,
}

impl FixtureVault {
    /// The parity fixture vault: the sample vault plus `fixtures/parity/vault-extra`.
    ///
    /// # Errors
    /// Returns an error when the copy, the catalog or its first indexing fails.
    pub fn parity() -> Result<Self> {
        Self::open(datalith_vault::testing::copy_parity_vault)
    }

    /// The sample vault alone, as the desktop captures saw it.
    ///
    /// # Errors
    /// Returns an error when the copy, the catalog or its first indexing fails.
    pub fn docs() -> Result<Self> {
        Self::open(datalith_vault::testing::copy_docs_vault)
    }

    fn open(copy: fn(&Path) -> std::io::Result<()>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("vault");
        copy(&root).context("copy the fixture vault")?;
        // The desktop opens every vault with the registered file types (ui/workspace.rs).
        let catalog = VaultCatalog::open(&root, registered_file_types())?;
        catalog.await_initial_sync()?;
        Ok(Self {
            root,
            catalog,
            _dir: dir,
        })
    }

    /// `path` relative to the vault root, with `/` separators.
    #[must_use]
    pub fn relative(&self, path: &Path) -> String {
        datalith_vault::base::path_text(path.strip_prefix(&self.root).unwrap_or(path))
    }
}
