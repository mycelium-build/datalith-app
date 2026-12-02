//! A vault environment for tests, with a read-only vault made of a few documentation files.
//!
//! The vault's own tests and, through the `test-support` feature, the tests of crates that
//! build on it install this environment automatically. Applications install their own with
//! [`crate::environment::init`].

use std::path::PathBuf;

use crate::environment::VaultEnvironment;
use crate::source::EmbeddedVault;

const FILES: &[(&str, &[u8])] = &[
    ("Basics.md", include_bytes!("../../../docs/vault/Basics.md")),
    (
        "Overview.base",
        include_bytes!("../../../docs/vault/Overview.base"),
    ),
    (
        "Tour.todotxt",
        include_bytes!("../../../docs/vault/Tour.todotxt"),
    ),
    (
        "Welcome.md",
        include_bytes!("../../../docs/vault/Welcome.md"),
    ),
    (
        "formats/Markdown.md",
        include_bytes!("../../../docs/vault/formats/Markdown.md"),
    ),
];

/// A read-only vault with the identity of the embedded documentation and some of its files.
pub const DOCUMENTATION: EmbeddedVault =
    EmbeddedVault::new("documentation", "Datalith Documentation", FILES);

static EMBEDDED_VAULTS: [EmbeddedVault; 1] = [DOCUMENTATION];

/// The test environment: [`DOCUMENTATION`] as the only embedded vault, the stable `.datalith`
/// layout and a temporary application data directory for each test thread.
#[must_use]
pub fn environment() -> VaultEnvironment {
    VaultEnvironment {
        embedded_vaults: &EMBEDDED_VAULTS,
        channel_directory: None,
        app_data_dir,
    }
}

fn app_data_dir() -> PathBuf {
    let test_name = std::thread::current()
        .name()
        .unwrap_or("test")
        .replace("::", "-");
    std::env::temp_dir().join(format!(
        "datalith-test-cache-{}-{test_name}",
        std::process::id()
    ))
}

/// The modification time every file of the parity fixture vault gets: old enough that
/// date-relative Base filters never match it, fixed so that time sorts are stable.
pub const PARITY_MTIME_SECS: u64 = 1_704_067_200; // 2024-01-01T00:00:00Z

fn repository_path(relative: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

/// Copies the sample vault (`docs/vault`) into `destination`, as the desktop captures saw it.
/// Every file gets [`PARITY_MTIME_SECS`] as its modification time.
///
/// # Errors
/// Returns the first copy error.
pub fn copy_docs_vault(destination: &std::path::Path) -> std::io::Result<()> {
    copy_fixture_tree(&repository_path("docs/vault"), destination)
}

/// Copies the parity fixture vault into `destination`: the sample vault (`docs/vault`) overlaid
/// with `fixtures/parity/vault-extra`. Every file gets [`PARITY_MTIME_SECS`] as its modification
/// time.
///
/// # Errors
/// Returns the first copy error.
pub fn copy_parity_vault(destination: &std::path::Path) -> std::io::Result<()> {
    copy_docs_vault(destination)?;
    copy_fixture_tree(&repository_path("fixtures/parity/vault-extra"), destination)
}

fn copy_fixture_tree(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_fixture_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
            let modified = std::time::UNIX_EPOCH
                .checked_add(std::time::Duration::from_secs(PARITY_MTIME_SECS))
                .unwrap_or(std::time::UNIX_EPOCH);
            std::fs::File::options()
                .write(true)
                .open(&target)?
                .set_modified(modified)?;
        }
    }
    Ok(())
}
