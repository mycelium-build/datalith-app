//! Purpose: describe what belongs in a folder, for the sorter to read.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use clap::Args;

use datalith_ai::Purposes;

use crate::common::vault;

/// The arguments of `datalith-cli purpose`.
#[derive(Args)]
pub struct PurposeArgs {
    /// The folder to describe, any path inside a vault.
    pub(crate) folder: PathBuf,
    /// The purpose text; words are joined. Omit to print the current purpose.
    pub(crate) text: Vec<String>,
    /// Remove the folder's purpose instead of setting it.
    #[arg(long)]
    pub(crate) remove: bool,
}

/// Run the purpose command: set, print, or remove one folder's purpose.
///
/// # Errors
///
/// Returns an error when the folder is not a directory inside a vault,
/// or the store cannot be read or written.
pub fn run(args: PurposeArgs) -> Result<ExitCode> {
    let PurposeArgs {
        folder,
        text,
        remove,
    } = args;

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
    let key = folder_key(&folder, &vault_root);

    if remove {
        if !text.is_empty() {
            bail!("--remove takes no purpose text");
        }
        Purposes::remove(&vault_root, &key)?;
        println!("purpose removed for {key}");
        return Ok(ExitCode::SUCCESS);
    }
    if text.is_empty() {
        match Purposes::load(&vault_root)?.text(&key) {
            Some(text) => println!("{text}"),
            None => println!("no purpose set for {key}"),
        }
        return Ok(ExitCode::SUCCESS);
    }
    Purposes::set(&vault_root, &key, &text.join(" "))?;
    println!("purpose set for {key}");
    Ok(ExitCode::SUCCESS)
}

/// The folder's key in the store: relative to the vault root, `.` for the root.
fn folder_key(folder: &Path, vault_root: &Path) -> String {
    folder.strip_prefix(vault_root).map_or_else(
        |_| folder.display().to_string(),
        |relative| {
            let text = relative.display().to_string();
            if text.is_empty() {
                ".".to_string()
            } else {
                text
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_vault_relative_and_the_root_is_a_dot() {
        let vault = Path::new("/vault");
        assert_eq!(folder_key(&vault.join("projects"), vault), "projects");
        assert_eq!(
            folder_key(&vault.join("projects").join("deep"), vault),
            "projects/deep"
        );
        assert_eq!(folder_key(vault, vault), ".");
    }
}
