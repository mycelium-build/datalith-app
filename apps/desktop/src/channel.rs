use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};

pub use datalith_core::channel::Channel;

/// The app's channel-local paths: application data and the vault's state folder.
pub trait ChannelPaths {
    /// Channel-local vault root: `.datalith[/{preview|dev}]`.
    /// Immutable vaults route to `app_data_dir()/immutable-vault-caches/{vault_id}`.
    fn vault_dir(self, root: &Path) -> Result<PathBuf>;
    /// Directory holding per-machine workspace JSON for `root`.
    fn workspace_dir(self, root: &Path) -> Result<PathBuf>;
    /// Per-machine workspace JSON file for `root`.
    fn workspace_file(self, root: &Path, machine_id: &str) -> Result<PathBuf>;
    /// Directory holding machine-independent workspace JSON for immutable vaults.
    fn immutable_workspace_dir(self) -> PathBuf;
    /// OS application-data root for this channel.
    fn app_data_dir(self) -> PathBuf;
}

impl ChannelPaths for Channel {
    fn vault_dir(self, root: &Path) -> Result<PathBuf> {
        datalith_vault::environment::vault_dir_with(
            root,
            self.vault_directory(),
            &self.app_data_dir(),
        )
    }

    fn workspace_dir(self, root: &Path) -> Result<PathBuf> {
        Ok(self.vault_dir(root)?.join("workspace"))
    }

    fn workspace_file(self, root: &Path, machine_id: &str) -> Result<PathBuf> {
        ensure!(
            !machine_id.is_empty()
                && machine_id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'),
            "Invalid machine identity"
        );
        Ok(self.workspace_dir(root)?.join(format!("{machine_id}.json")))
    }

    fn immutable_workspace_dir(self) -> PathBuf {
        self.app_data_dir().join("immutable-vaults-workspaces")
    }

    fn app_data_dir(self) -> PathBuf {
        #[cfg(test)]
        {
            let test_name = std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-");
            std::env::temp_dir().join(format!(
                "datalith-test-cache-{}-{}-{test_name}",
                self.stem(),
                std::process::id()
            ))
        }
        #[cfg(not(test))]
        {
            dirs::data_dir().unwrap_or_default().join(self.stem())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_files_are_per_channel_and_stable_keeps_its_path() {
        let root = Path::new("vault");
        let machine = "a1b2c3";
        assert_eq!(
            Channel::Stable.workspace_file(root, machine).unwrap(),
            root.join(".datalith/workspace/a1b2c3.json")
        );
        assert_eq!(
            Channel::Preview.workspace_file(root, machine).unwrap(),
            root.join(".datalith/preview/workspace/a1b2c3.json")
        );
        assert_eq!(
            Channel::Dev.workspace_file(root, machine).unwrap(),
            root.join(".datalith/dev/workspace/a1b2c3.json")
        );
        assert!(Channel::Stable.workspace_file(root, "").is_err());
        assert!(Channel::Stable.workspace_file(root, "not valid!").is_err());
    }

    #[test]
    fn channels_have_separate_data_and_installation_identities() {
        let channels = [Channel::Stable, Channel::Preview, Channel::Dev];
        for (ix, channel) in channels.iter().enumerate() {
            for other in channels.iter().skip(ix + 1) {
                assert_ne!(channel.stem(), other.stem());
                assert_ne!(channel.identifier(), other.identifier());
                assert_ne!(channel.product_name(), other.product_name());
                assert_ne!(channel.app_data_dir(), other.app_data_dir());
            }
        }
        assert_eq!(Channel::Stable.stem(), "datalith");
        assert_eq!(Channel::Dev.update_endpoint(), None);
        assert_ne!(
            Channel::Stable.update_endpoint(),
            Channel::Preview.update_endpoint()
        );
    }

    #[test]
    fn immutable_vault_caches_are_channel_local_application_data() {
        crate::app::docs::init_environment();
        let root = crate::app::docs::DOCUMENTATION.root();
        let stable = Channel::Stable.vault_dir(&root).unwrap();
        let preview = Channel::Preview.vault_dir(&root).unwrap();
        assert_ne!(stable, preview);
        assert!(stable.ends_with("immutable-vault-caches/documentation"));
        assert!(preview.ends_with("immutable-vault-caches/documentation"));
        assert!(!stable.starts_with(&root));
        assert!(!preview.starts_with(&root));
        assert!(
            Channel::Stable
                .vault_dir(&Path::new("datalith-embedded:").join("unknown"))
                .is_err()
        );
    }

    #[test]
    fn immutable_workspace_dir_is_channel_local_application_data() {
        let stable = Channel::Stable.immutable_workspace_dir();
        let preview = Channel::Preview.immutable_workspace_dir();
        assert_ne!(stable, preview);
        assert!(stable.ends_with("immutable-vaults-workspaces"));
        assert!(preview.ends_with("immutable-vaults-workspaces"));
    }
}
