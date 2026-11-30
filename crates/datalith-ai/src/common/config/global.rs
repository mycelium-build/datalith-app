//! Global config file: the machine-level registry, in the OS config dir.

use std::path::PathBuf;

/// File name of the global config, next to the other Datalith settings.
pub(super) const GLOBAL_FILE: &str = "ai.toml";

/// Where the global config lives, or `None` outside a desktop profile.
pub(super) fn file() -> Option<PathBuf> {
    dirs::config_dir().map(|config| config.join("datalith").join(GLOBAL_FILE))
}
