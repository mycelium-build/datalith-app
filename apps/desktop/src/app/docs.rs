//! The documentation chest is read directly from the build-time resource bundle.

use std::path::PathBuf;

use datalith_chest::{environment, source::EmbeddedChest};
include!(concat!(env!("OUT_DIR"), "/docs_chest.rs"));
pub const DOCUMENTATION: EmbeddedChest =
    EmbeddedChest::new("documentation", "Datalith Documentation", DOCS_FILES);

pub fn init_environment() {
    let channel = crate::channel::Channel::current();
    environment::init(environment::ChestEnvironment {
        embedded_chests: &[DOCUMENTATION],
        channel_directory: (channel != crate::channel::Channel::Stable).then(|| channel.name()),
        app_data_dir: super::data_dir,
    });
}

pub const DOCS_CHEST_NAME: &str = DOCUMENTATION.name();
pub const WELCOME_NOTE: &str = "Welcome.md";

pub fn docs_chest_path() -> PathBuf {
    DOCUMENTATION.root()
}
