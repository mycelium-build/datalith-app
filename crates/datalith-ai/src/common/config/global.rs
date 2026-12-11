//! Global config file: the machine-level registry, in the OS config dir.

use std::path::PathBuf;

use datalith_core::channel::Channel;

/// File name of the global config, next to the other Datalith settings.
pub(super) const GLOBAL_FILE: &str = "ai.toml";

/// Where the global config lives, or `None` outside a desktop profile:
/// the channel's application-data folder, next to the app's settings.
pub(super) fn file() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join(Channel::current().stem()).join(GLOBAL_FILE))
}
