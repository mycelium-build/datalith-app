//! Command line settings page: quick start and shell PATH setup.

use std::path::{Path, PathBuf};

use gpui_kit::component::setting::{SettingGroup, SettingItem};
use gpui_kit::component::{ActiveTheme, Sizable, button::Button, h_flex};
use gpui_kit::{IntoElement, ParentElement, SharedString, Styled, div};

use super::SettingsView;
use crate::app::system;
use crate::channel::Channel;
use crate::ui::notifications;

impl SettingsView {
    pub(super) fn cli_group() -> SettingGroup {
        let help_command = format!("{} --help", Channel::current().stem());
        SettingGroup::new().title("Command Line").items(
            std::iter::once(command_item(
                "cli-help-copy",
                help_command,
                "Start here in your terminal to see the available commands.".to_string(),
            ))
            .chain(cli_install_command().map(|install| {
                command_item("cli-install-copy", install.command, install.description)
            })),
        )
    }
}

/// One copyable terminal command row.
fn command_item(id: &'static str, command: String, description: String) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let copied = command.clone();
        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(cx.theme().muted_foreground)
                    .child(command.clone()),
            )
            .child(
                Button::new(SharedString::from(id))
                    .small()
                    .label("Copy")
                    .on_click(move |_, _, cx| {
                        if let Err(error) = system::copy_text(&copied) {
                            notifications::push_window_notification(
                                cx,
                                notifications::copy_command_failed(&error),
                            );
                        }
                    }),
            )
            .into_any_element()
    })
    .description(description)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CliInstallCommand {
    command: String,
    description: String,
}

/// The command linking the CLI and app commands bundled in the macOS app
/// or the `AppImage` when no usual PATH directory has them yet.
/// Homebrew, the Linux packages and the Windows installer put them on the PATH themselves.
fn cli_install_command() -> Option<CliInstallCommand> {
    static COMMAND: std::sync::OnceLock<Option<CliInstallCommand>> = std::sync::OnceLock::new();
    COMMAND.get_or_init(compute_cli_install_command).clone()
}

fn compute_cli_install_command() -> Option<CliInstallCommand> {
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    if !cfg!(target_os = "macos") && appimage.is_none() {
        return None;
    }
    let channel = Channel::current();
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let (cli_target, app_target, use_sudo) = if let Some(appimage) = appimage {
        // Confirm this AppImage bundles the channel's CLI before offering links.
        if !exe_dir.join(channel.stem()).is_file() {
            return None;
        }
        (appimage.clone(), appimage, false)
    } else {
        let bundled_cli = exe_dir.join("cli");
        let bundled_app = exe_dir.join(channel.app_executable());
        if !bundled_cli.is_file() || !bundled_app.is_file() {
            return None;
        }
        (bundled_cli, bundled_app, true)
    };

    let mut directories = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    directories.extend(dirs::home_dir().map(|home| home.join(".local/bin")));
    directories.extend(
        std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths),
    );
    build_cli_install_command(channel, &cli_target, &app_target, &directories, use_sudo)
}

fn build_cli_install_command(
    channel: Channel,
    cli_target: &Path,
    app_target: &Path,
    directories: &[PathBuf],
    use_sudo: bool,
) -> Option<CliInstallCommand> {
    let entries = [
        (channel.stem(), cli_target),
        (channel.app_executable(), app_target),
    ];
    let missing: Vec<(&str, &Path)> = entries
        .into_iter()
        .filter(|(name, target)| !command_installed(name, target, directories))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let (mkdir, link_prefix, dest_dir) = if use_sudo {
        (
            "sudo mkdir -p /usr/local/bin",
            "sudo ln -sf",
            "/usr/local/bin",
        )
    } else {
        ("mkdir -p ~/.local/bin", "ln -sf", "~/.local/bin")
    };
    let mut parts = vec![mkdir.to_string()];
    for (name, target) in &missing {
        parts.push(format!(
            "{link_prefix} {} {dest_dir}/{name}",
            shell_quote(&target.to_string_lossy())
        ));
    }
    let names = match missing.as_slice() {
        [(only, _)] => (*only).to_string(),
        [(first, _), (second, _)] => format!("{first} and {second}"),
        _ => channel.stem().to_string(),
    };
    Some(CliInstallCommand {
        command: parts.join(" && "),
        description: format!("Run once in a terminal to use {names}."),
    })
}

fn command_installed(name: &str, expected_target: &Path, directories: &[PathBuf]) -> bool {
    let expected = std::fs::canonicalize(expected_target).ok();
    directories.iter().any(|directory| {
        let candidate = directory.join(name);
        if !candidate.exists() {
            return false;
        }
        match (&expected, std::fs::canonicalize(&candidate).ok()) {
            (Some(expected), Some(actual)) => actual == *expected,
            _ => true,
        }
    })
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(
            shell_quote("/Applications/Datalith.app"),
            "'/Applications/Datalith.app'"
        );
        assert_eq!(
            shell_quote("/Users/o'neil/Datalith Preview.app"),
            "'/Users/o'\\''neil/Datalith Preview.app'"
        );
    }

    #[test]
    fn cli_install_command_generates_both_and_partial_links() {
        let root = std::env::temp_dir().join(format!(
            "datalith-cli-install-test-{}-{:016x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let bin_dir = root.join("bin");
        let app_dir = root.join("Datalith Preview.app/Contents/MacOS");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::create_dir_all(&app_dir).unwrap();
        let cli_bin = app_dir.join("cli");
        let app_bin = app_dir.join("datalith-preview-app");
        let old_gui = app_dir.join("datalith-preview");
        std::fs::write(&cli_bin, b"cli").unwrap();
        std::fs::write(&app_bin, b"app").unwrap();
        std::fs::write(&old_gui, b"old").unwrap();

        let both = build_cli_install_command(
            Channel::Preview,
            &cli_bin,
            &app_bin,
            std::slice::from_ref(&bin_dir),
            true,
        )
        .unwrap();
        assert_eq!(
            both.description,
            "Run once in a terminal to use datalith-preview and datalith-preview-app."
        );
        assert!(both.command.contains("/usr/local/bin/datalith-preview"));
        assert!(both.command.contains("/usr/local/bin/datalith-preview-app"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            // A stale link pointing to the legacy GUI path should still prompt to replace it.
            symlink(&old_gui, bin_dir.join("datalith-preview")).unwrap();
            let stale = build_cli_install_command(
                Channel::Preview,
                &cli_bin,
                &app_bin,
                std::slice::from_ref(&bin_dir),
                true,
            )
            .unwrap();
            assert!(stale.command.contains("/usr/local/bin/datalith-preview "));

            // Linking the real CLI leaves only the app launcher missing.
            std::fs::remove_file(bin_dir.join("datalith-preview")).unwrap();
            symlink(&cli_bin, bin_dir.join("datalith-preview")).unwrap();
            let app_only = build_cli_install_command(
                Channel::Preview,
                &cli_bin,
                &app_bin,
                std::slice::from_ref(&bin_dir),
                true,
            )
            .unwrap();
            assert_eq!(
                app_only.description,
                "Run once in a terminal to use datalith-preview-app."
            );
            assert!(
                !app_only
                    .command
                    .contains("/usr/local/bin/datalith-preview ")
            );
            assert!(
                app_only
                    .command
                    .contains("/usr/local/bin/datalith-preview-app")
            );

            // Linking both hides the prompt.
            symlink(&app_bin, bin_dir.join("datalith-preview-app")).unwrap();
            assert!(
                build_cli_install_command(
                    Channel::Preview,
                    &cli_bin,
                    &app_bin,
                    std::slice::from_ref(&bin_dir),
                    true,
                )
                .is_none()
            );
        }

        std::fs::remove_dir_all(root).unwrap();
    }
}
