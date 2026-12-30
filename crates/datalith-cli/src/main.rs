//! Datalith command line: every vault operation, for terminals and AI agents.

#![deny(warnings)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

mod commands;
mod common;

use std::process::ExitCode;

use anyhow::Result;
use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use datalith_core::channel::Channel;

/// The release tag stamped by release CI, if this is a release build.
const RELEASE_TAG: Option<&str> = option_env!("DATALITH_RELEASE_TAG");

#[derive(Parser)]
#[command(name = "datalith", version, about = "The Datalith command line")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// Every subcommand of the Datalith command line, one variant per command.
#[derive(Subcommand)]
enum Command {
    /// Search a vault with full-text, hybrid, or semantic search, or configure defaults.
    Search(commands::SearchArgs),
    /// List, regenerate, or delete vault vector databases.
    Vectors(commands::VectorsArgs),
    /// Sort one note into the vault's folder tree, or set the sorting defaults.
    Sort(commands::SortArgs),
    /// Print, set, or remove a folder's purpose for the sorter.
    Purpose(commands::PurposeArgs),
    /// The AI services models run on, and their API keys.
    Provider(commands::ProviderArgs),
    /// The models of the providers.
    Model(commands::ModelArgs),
}

fn version() -> &'static str {
    version_from_tag(RELEASE_TAG)
}

fn version_from_tag(tag: Option<&'static str>) -> &'static str {
    tag.map_or(env!("CARGO_PKG_VERSION"), |tag| {
        tag.strip_prefix('v').unwrap_or(tag)
    })
}

fn cli_command(channel: Channel) -> clap::Command {
    Cli::command()
        .name(channel.stem())
        .bin_name(channel.stem())
        .version(version())
}

fn main() -> ExitCode {
    let channel = Channel::current();
    let matches = cli_command(channel).get_matches();
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => error.exit(),
    };
    match dispatch(cli) {
        Ok(code) => code,
        Err(error) if datalith_vault::is_database_in_use(&error) => {
            eprintln!(
                "{}: The vault database is in use. Wait for the other Datalith command to finish, or close the app, then try again.",
                channel.stem()
            );
            ExitCode::from(1)
        }
        Err(error) => {
            eprintln!("{}: {error:#}", channel.stem());
            ExitCode::from(1)
        }
    }
}

/// Run one command. A command decides its own exit code: a plan or an
/// applied sort is a success, an undecided walk is a verdict of its own,
/// an error aborts.
fn dispatch(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Search(args) => commands::search::run(args),
        Command::Vectors(args) => commands::vectors::run(args),
        Command::Sort(args) => commands::sort::run(args),
        Command::Purpose(args) => commands::purpose::run(args),
        Command::Provider(args) => commands::provider::run(args),
        Command::Model(args) => commands::model::run(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_uses_stamped_release_tag_without_v_prefix() {
        assert_eq!(version_from_tag(Some("v1.2.0")), "1.2.0");
        assert_eq!(version_from_tag(Some("v1.2.0-rc.2")), "1.2.0-rc.2");
        assert_eq!(version_from_tag(None), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn command_name_and_version_follow_channel() {
        for (channel, expected_name) in [
            (Channel::Stable, "datalith"),
            (Channel::Preview, "datalith-preview"),
            (Channel::Dev, "datalith-dev"),
        ] {
            let mut cmd = cli_command(channel);
            assert_eq!(
                cmd.render_version(),
                format!("{expected_name} {}\n", version())
            );
            let help = cmd.render_help().to_string();
            assert!(
                help.contains(&format!("Usage: {expected_name} <COMMAND>")),
                "unexpected help for {expected_name}:\n{help}"
            );
        }
    }
}
