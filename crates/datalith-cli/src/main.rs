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
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "datalith-cli", version, about = "The Datalith command line")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// Every subcommand of the Datalith command line, one variant per command.
#[derive(Subcommand)]
enum Command {
    /// Sort one note into the vault's folder tree with a decision model.
    Sort(commands::SortArgs),
    /// Set, print, or remove a folder's purpose for the sorter.
    Purpose(commands::PurposeArgs),
    /// Store or remove a provider's API key in the OS keychain.
    Key(commands::KeyArgs),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("datalith-cli: {error:#}");
            ExitCode::from(1)
        }
    }
}

/// Run one command. A command decides its own exit code: a plan or an
/// applied sort is a success, an undecided walk is a verdict of its own,
/// an error aborts.
fn dispatch(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Sort(args) => commands::sort::run(args),
        Command::Purpose(args) => commands::purpose::run(args),
        Command::Key(args) => commands::key::run(args),
    }
}
