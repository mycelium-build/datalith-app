use std::path::{Path, PathBuf};

use anyhow::{Result, ensure};

pub use datalith_core::channel::Channel;

/// OS application-data root for `channel`.
pub fn app_data_dir(channel: Channel) -> PathBuf {
    #[cfg(test)]
    {
        let test_name = std::thread::current()
            .name()
            .unwrap_or("test")
            .replace("::", "-");
        std::env::temp_dir().join(format!(
            "datalith-test-cache-{}-{}-{test_name}",
            channel.stem(),
            std::process::id()
        ))
    }
    #[cfg(not(test))]
    {
        dirs::data_dir().unwrap_or_default().join(channel.stem())
    }
}

/// Channel-local vault root: `.datalith[/{preview|dev}]`.
/// Immutable vaults route to `app_data_dir()/immutable-vault-caches/{vault_id}`.
pub fn vault_dir(channel: Channel, root: &Path) -> Result<PathBuf> {
    datalith_vault::environment::vault_dir_with(
        root,
        channel.vault_directory(),
        &app_data_dir(channel),
    )
}

/// Directory holding per-machine workspace JSON for `root`.
fn workspace_dir(channel: Channel, root: &Path) -> Result<PathBuf> {
    Ok(vault_dir(channel, root)?.join("workspace"))
}

/// Per-machine workspace JSON file for `root`.
pub fn workspace_file(channel: Channel, root: &Path, machine_id: &str) -> Result<PathBuf> {
    ensure!(
        !machine_id.is_empty()
            && machine_id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-'),
        "Invalid machine identity"
    );
    Ok(workspace_dir(channel, root)?.join(format!("{machine_id}.json")))
}

/// Directory holding machine-independent workspace JSON for immutable vaults.
pub fn immutable_workspace_dir(channel: Channel) -> PathBuf {
    app_data_dir(channel).join("immutable-vaults-workspaces")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_files_are_per_channel_and_stable_keeps_its_path() {
        let root = Path::new("vault");
        let machine = "a1b2c3";
        assert_eq!(
            workspace_file(Channel::Stable, root, machine).unwrap(),
            root.join(".datalith/workspace/a1b2c3.json")
        );
        assert_eq!(
            workspace_file(Channel::Preview, root, machine).unwrap(),
            root.join(".datalith/preview/workspace/a1b2c3.json")
        );
        assert_eq!(
            workspace_file(Channel::Dev, root, machine).unwrap(),
            root.join(".datalith/dev/workspace/a1b2c3.json")
        );
        assert!(workspace_file(Channel::Stable, root, "").is_err());
        assert!(workspace_file(Channel::Stable, root, "not valid!").is_err());
    }

    #[test]
    fn channels_have_separate_data_and_installation_identities() {
        let channels = [Channel::Stable, Channel::Preview, Channel::Dev];
        for (ix, channel) in channels.iter().enumerate() {
            for other in channels.iter().skip(ix + 1) {
                assert_ne!(channel.stem(), other.stem());
                assert_ne!(channel.app_executable(), other.app_executable());
                assert_ne!(channel.identifier(), other.identifier());
                assert_ne!(channel.product_name(), other.product_name());
                assert_ne!(app_data_dir(*channel), app_data_dir(*other));
            }
            assert_ne!(channel.stem(), channel.app_executable());
        }
        assert_eq!(Channel::Stable.stem(), "datalith");
        assert_eq!(Channel::Stable.app_executable(), "datalith-app");
        assert_eq!(Channel::Preview.stem(), "datalith-preview");
        assert_eq!(Channel::Preview.app_executable(), "datalith-preview-app");
        assert_eq!(Channel::Dev.stem(), "datalith-dev");
        assert_eq!(Channel::Dev.app_executable(), "datalith-dev-app");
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
        let stable = vault_dir(Channel::Stable, &root).unwrap();
        let preview = vault_dir(Channel::Preview, &root).unwrap();
        assert_ne!(stable, preview);
        assert!(stable.ends_with("immutable-vault-caches/documentation"));
        assert!(preview.ends_with("immutable-vault-caches/documentation"));
        assert!(!stable.starts_with(&root));
        assert!(!preview.starts_with(&root));
        assert!(
            vault_dir(
                Channel::Stable,
                &Path::new("datalith-embedded:").join("unknown")
            )
            .is_err()
        );
    }

    #[test]
    fn immutable_workspace_dir_is_channel_local_application_data() {
        let stable = immutable_workspace_dir(Channel::Stable);
        let preview = immutable_workspace_dir(Channel::Preview);
        assert_ne!(stable, preview);
        assert!(stable.ends_with("immutable-vaults-workspaces"));
        assert!(preview.ends_with("immutable-vaults-workspaces"));
    }
}
