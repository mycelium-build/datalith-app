//! A chest environment for tests, with a read-only chest made of a few documentation files.
//!
//! The chest's own tests and, through the `test-support` feature, the tests of crates that
//! build on it install this environment automatically. Applications install their own with
//! [`crate::environment::init`].

use std::path::PathBuf;

use crate::environment::ChestEnvironment;
use crate::source::EmbeddedChest;

const FILES: &[(&str, &[u8])] = &[
    ("Basics.md", include_bytes!("../../../docs/chest/Basics.md")),
    (
        "Overview.base",
        include_bytes!("../../../docs/chest/Overview.base"),
    ),
    (
        "Tour.todotxt",
        include_bytes!("../../../docs/chest/Tour.todotxt"),
    ),
    (
        "Welcome.md",
        include_bytes!("../../../docs/chest/Welcome.md"),
    ),
    (
        "formats/Markdown.md",
        include_bytes!("../../../docs/chest/formats/Markdown.md"),
    ),
];

/// A read-only chest with the identity of the embedded documentation and some of its files.
pub const DOCUMENTATION: EmbeddedChest =
    EmbeddedChest::new("documentation", "Datalith Documentation", FILES);

static EMBEDDED_CHESTS: [EmbeddedChest; 1] = [DOCUMENTATION];

/// The test environment: [`DOCUMENTATION`] as the only embedded chest, the stable `.datalith`
/// layout and a temporary application data directory for each test thread.
#[must_use]
pub fn environment() -> ChestEnvironment {
    ChestEnvironment {
        embedded_chests: &EMBEDDED_CHESTS,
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
