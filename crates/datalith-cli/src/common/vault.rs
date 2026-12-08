//! Vault plumbing shared by commands: finding the enclosing vault, and
//! applying moves through the vault catalog so backlinks follow.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

use datalith_core::channel::Channel;
use datalith_vault::VaultCatalog;

/// How long to wait for the vault catalog before applying a movement.
const CATALOG_READY_TIMEOUT: Duration = Duration::from_secs(10);

/// Walk up from `start` to the enclosing Datalith vault root, if there is one.
pub fn discover_vault(start: &Path) -> Option<PathBuf> {
    let start = start.canonicalize().ok()?;
    std::iter::successors(Some(start.as_path()), |dir: &&Path| Path::parent(dir)).find_map(|dir| {
        dir.join(datalith_vault::DATALITH_DIR_NAME)
            .is_dir()
            .then(|| dir.to_path_buf())
    })
}

/// Open the vault catalog at `vault_root` and wait until its initial scan completes.
///
/// # Errors
///
/// Returns an error when the catalog cannot be opened, fails its scan, or times out.
pub fn open_catalog(vault_root: &Path) -> Result<VaultCatalog> {
    datalith_vault::environment::init(datalith_vault::environment::VaultEnvironment {
        embedded_vaults: &[],
        channel_directory: Channel::current().vault_directory(),
        app_data_dir: || {
            dirs::data_dir()
                .unwrap_or_default()
                .join(Channel::current().stem())
        },
    });
    let catalog = VaultCatalog::open(
        vault_root,
        datalith_core::file_types::registered_file_types(),
    )
    .with_context(|| format!("Failed to open the vault at {}", vault_root.display()))?;
    let start = std::time::Instant::now();
    loop {
        match catalog.state() {
            datalith_vault::CatalogState::Ready => return Ok(catalog),
            datalith_vault::CatalogState::Failed => {
                bail!(
                    "The vault catalog failed its initial scan of {}",
                    vault_root.display()
                );
            }
            datalith_vault::CatalogState::Syncing => {
                ensure!(
                    start.elapsed() <= CATALOG_READY_TIMEOUT,
                    "The vault catalog of {} did not finish its initial scan in time",
                    vault_root.display()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A fresh temporary directory, canonicalized so it compares equal to what
    /// `discover_vault` returns.
    fn fresh_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-cli-{name}-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    #[test]
    fn the_vault_is_found_by_walking_up_to_the_state_folder() {
        let root = fresh_dir("vault");
        fs::create_dir_all(root.join(datalith_vault::DATALITH_DIR_NAME)).unwrap();
        let deep = root.join("a").join("b");
        fs::create_dir_all(&deep).unwrap();

        assert_eq!(discover_vault(&deep).as_deref(), Some(root.as_path()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_nearest_state_folder_wins_over_an_outer_vault() {
        let outer = fresh_dir("outer");
        let inner = outer.join("inner");
        fs::create_dir_all(&inner).unwrap();
        fs::create_dir_all(outer.join(datalith_vault::DATALITH_DIR_NAME)).unwrap();
        fs::create_dir_all(inner.join(datalith_vault::DATALITH_DIR_NAME)).unwrap();

        assert_eq!(discover_vault(&inner).as_deref(), Some(inner.as_path()));
        fs::remove_dir_all(outer).unwrap();
    }
}
