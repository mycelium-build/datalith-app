//! Purpose: describe what belongs in a folder, for the sorter to read.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use clap::{Args, Subcommand};

use datalith_ai::Purposes;

use crate::common::{prompt, vault};

/// The arguments of `datalith-cli purpose`.
#[derive(Args)]
pub struct PurposeArgs {
    #[command(subcommand)]
    pub(crate) action: PurposeAction,
}

/// What to do with a folder's purpose. The folder is asked on a terminal when omitted.
#[derive(Subcommand)]
pub enum PurposeAction {
    /// Print the folder's purpose.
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
    /// Remove the folder's purpose.
    Remove {
        /// Any folder inside a vault.
        folder: Option<PathBuf>,
    },
}

/// Run the purpose command: print, set, or remove one folder's purpose.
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
    let key = datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(&folder),
        datalith_vault::path::normalized_path(&vault_root),
    )?
    .unwrap_or_else(|| ".".to_string());

    match action {
        Action::Get => match Purposes::load(&vault_root)?.text(&key) {
            Some(text) => println!("{text}"),
            None => println!("no purpose set for {key}"),
        },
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
    }
    Ok(ExitCode::SUCCESS)
}

enum Action {
    Get,
    Set(Vec<String>),
    Remove,
}
