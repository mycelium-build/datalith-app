//! Purpose: manage folder purposes, exclusions, and inbox markers for the sorter.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use clap::{Args, Subcommand};

use datalith_ai::Purposes;

use crate::common::{prompt, vault};

/// The arguments of `datalith purpose`.
#[derive(Args)]
pub struct PurposeArgs {
    #[command(subcommand)]
    pub(crate) action: PurposeAction,
}

/// What to do with a folder's sorting rules. The folder is asked on a terminal when omitted.
#[derive(Subcommand)]
pub enum PurposeAction {
    /// Print the folder's purpose and flags (`exclude`, `inbox`).
    Get {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
    },
    /// Describe what belongs in the folder, for the sorter to read.
    Set {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
        /// The purpose text; words are joined.
        text: Vec<String>,
    },
    /// Remove the folder's purpose text (keeps `exclude` / `inbox` flags if set).
    Remove {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
    },
    /// Exclude the folder (and its subtree) from sort destinations.
    Exclude {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
    },
    /// Re-include a previously excluded folder as a sort destination.
    Include {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
    },
    /// Mark (or unmark with `--remove`) a folder as an inbox whose notes are sorted out.
    Inbox {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
        /// Remove the inbox marker instead of setting it.
        #[arg(long)]
        remove: bool,
    },
}

/// Run the purpose command: print, set, remove, exclude, include, or mark inbox.
///
/// # Errors
///
/// Returns an error when the folder is not a directory inside a vault,
/// a required value is missing outside a terminal,
/// or the store cannot be read or written.
pub fn run(args: PurposeArgs) -> Result<ExitCode> {
    let (folder, action) = match args.action {
        PurposeAction::Get { folder } => (folder, Action::Get),
        PurposeAction::Set { folder, text } => (folder, Action::Set(text)),
        PurposeAction::Remove { folder } => (folder, Action::Remove),
        PurposeAction::Exclude { folder } => (folder, Action::Exclude(true)),
        PurposeAction::Include { folder } => (folder, Action::Exclude(false)),
        PurposeAction::Inbox { folder, remove } => (folder, Action::Inbox(!remove)),
    };
    let folder = PathBuf::from(prompt::text(
        folder.map(|folder| folder.display().to_string()),
        "Folder",
        "<FOLDER>",
        None,
    )?);
    let folder = folder.canonicalize().with_context(|| {
        format!(
            "The folder {} does not exist or cannot be read",
            folder.display()
        )
    })?;
    if !folder.is_dir() {
        bail!("{} is a file, not a folder", folder.display());
    }
    let Some(vault_root) = vault::discover_vault(&folder) else {
        bail!(
            "{} is inside no Datalith vault (no {} folder found by walking up)",
            folder.display(),
            datalith_vault::DATALITH_DIR_NAME
        );
    };
    datalith_vault::path::visible_relative_path(&vault_root, &folder)?;
    let key = datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(&folder),
        datalith_vault::path::normalized_path(&vault_root),
    )?
    .unwrap_or_else(|| ".".to_string());

    match action {
        Action::Get => print_entry(&Purposes::load(&vault_root)?, &key),
        Action::Set(words) => {
            let text = prompt::text(
                (!words.is_empty()).then(|| words.join(" ")),
                "Purpose",
                "<TEXT>",
                None,
            )?;
            if text.is_empty() {
                bail!("The purpose is empty; use purpose remove to clear it");
            }
            Purposes::set(&vault_root, &key, &text)?;
            println!("purpose set for {key}");
        }
        Action::Remove => {
            Purposes::remove(&vault_root, &key)?;
            println!("purpose removed for {key}");
        }
        Action::Exclude(excluded) => {
            Purposes::set_excluded(&vault_root, &key, excluded)?;
            if excluded {
                println!("{key} excluded from sorting");
            } else {
                println!("{key} included in sorting");
            }
        }
        Action::Inbox(inbox) => {
            Purposes::set_inbox(&vault_root, &key, inbox)?;
            if inbox {
                println!("{key} marked as inbox");
            } else {
                println!("{key} unmarked as inbox");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn print_entry(purposes: &Purposes, key: &str) {
    let Some(entry) = purposes.entry(key) else {
        println!("no purpose set for {key}");
        return;
    };
    let mut flags = Vec::new();
    if entry.exclude {
        flags.push("excluded");
    }
    if entry.inbox {
        flags.push("inbox");
    }
    match (!entry.text.is_empty(), flags.is_empty()) {
        (true, true) => println!("{}", entry.text),
        (true, false) => println!("{} [{}]", entry.text, flags.join(", ")),
        (false, false) => println!("[{}]", flags.join(", ")),
        (false, true) => println!("no purpose set for {key}"),
    }
}

enum Action {
    Get,
    Set(Vec<String>),
    Remove,
    Exclude(bool),
    Inbox(bool),
}
