//! Key: store or remove a provider's API key in the OS keychain.

use std::io::{BufRead, IsTerminal};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use clap::{Args, Subcommand};

use datalith_ai::{AiConfig, GlobalConfig, keys};

/// The arguments of `datalith-cli key`.
#[derive(Args)]
pub struct KeyArgs {
    #[command(subcommand)]
    pub(crate) action: KeyAction,
}

/// What to do with the provider's key.
#[derive(Subcommand)]
pub enum KeyAction {
    /// Store the key, replacing any previous one.
    /// Typed without echo on a terminal, read from stdin otherwise.
    Set {
        /// The provider's name in the AI config.
        provider: String,
    },
    /// Remove the stored key.
    Remove {
        /// The provider's name in the AI config.
        provider: String,
    },
}

/// Run the key command.
///
/// # Errors
///
/// Returns an error when the provider is not configured,
/// the key is empty, or the keychain fails.
pub fn run(args: KeyArgs) -> Result<ExitCode> {
    match args.action {
        KeyAction::Set { provider } => {
            let config = GlobalConfig::load()?;
            if !config.providers.contains_key(&provider) {
                let file = AiConfig::global_file()
                    .map_or_else(|| "ai.toml".to_string(), |path| path.display().to_string());
                bail!("No provider named {provider} in {file}");
            }
            let key = read_key(&provider)?;
            if key.is_empty() {
                bail!("The key is empty, nothing stored");
            }
            keys::set(&provider, &key)?;
            println!("key stored for {provider}");
        }
        KeyAction::Remove { provider } => {
            keys::delete(&provider)?;
            println!("key removed for {provider}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The key, typed without echo on a terminal or read as one line of stdin.
fn read_key(provider: &str) -> Result<String> {
    let key = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("API key for {provider}: "))
            .context("Failed to read the key from the terminal")?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .context("Failed to read the key from stdin")?;
        line
    };
    Ok(key.trim().to_string())
}
