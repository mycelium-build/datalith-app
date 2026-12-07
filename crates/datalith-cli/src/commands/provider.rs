//! Provider: the AI services models run on, with their API key in the OS keychain.

use std::process::ExitCode;

use anyhow::{Result, bail};

use clap::{Args, Subcommand, ValueEnum};

use datalith_ai::{ApiKind, GlobalConfig, Provider, keys};
use datalith_core::channel::Channel;

use crate::common::prompt;

/// The arguments of `datalith provider`.
#[derive(Args)]
pub struct ProviderArgs {
    #[command(subcommand)]
    pub(crate) action: ProviderAction,
}

/// What to do with providers. Omitted options are asked on a terminal.
#[derive(Subcommand)]
pub enum ProviderAction {
    /// List the providers.
    List,
    /// Add a provider.
    Add {
        /// The provider's name, also its keychain account.
        name: Option<String>,
        /// The decision API the service speaks.
        #[arg(long)]
        kind: Option<Kind>,
        /// The service's base URL, up to the version segment.
        #[arg(long)]
        base_url: Option<String>,
        /// Store an API key: typed without echo, or read from stdin when piped.
        #[arg(long)]
        key: bool,
    },
    /// Change a provider.
    Edit {
        /// The provider to change.
        name: Option<String>,
        /// A new name; its models and key follow.
        #[arg(long)]
        rename: Option<String>,
        #[arg(long)]
        kind: Option<Kind>,
        #[arg(long)]
        base_url: Option<String>,
        /// Replace the API key: typed without echo, or read from stdin when piped.
        #[arg(long)]
        key: bool,
    },
    /// Remove a provider no model uses, and its key.
    Remove {
        /// The provider to remove.
        name: Option<String>,
    },
    /// Store or remove a provider's API key.
    Key {
        /// The provider whose key changes.
        name: Option<String>,
        /// Remove the stored key instead.
        #[arg(long)]
        remove: bool,
    },
}

/// The decision API a provider speaks.
#[derive(Clone, Copy, ValueEnum)]
pub enum Kind {
    /// `POST /decisions`: `OpenAI`, LM Studio.
    Openai,
    /// `POST /systemone`: `OpenRouter`, LM Studio, Liquid.
    Systemone,
}

impl From<Kind> for ApiKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Openai => Self::OpenAi,
            Kind::Systemone => Self::SystemOne,
        }
    }
}

/// The kind's name, as `--kind` and `ai.toml` spell it.
pub const fn kind_name(kind: ApiKind) -> &'static str {
    match kind {
        ApiKind::OpenAi => "openai",
        ApiKind::SystemOne => "systemone",
    }
}

/// Run the provider command.
///
/// # Errors
///
/// Returns an error when an edit breaks a registry rule,
/// a required value is missing outside a terminal,
/// or the config file or the keychain fails.
pub fn run(args: ProviderArgs) -> Result<ExitCode> {
    let mut config = GlobalConfig::load()?;
    match args.action {
        ProviderAction::List => list(&config),
        ProviderAction::Add {
            name,
            kind,
            base_url,
            key,
        } => {
            let flags_only = name.is_some() && kind.is_some() && base_url.is_some();
            let name = prompt::text(name, "Name", "<NAME>", None)?;
            let kind = ask_kind(kind.map(ApiKind::from), ApiKind::OpenAi)?;
            let base_url = prompt::text(
                base_url,
                "Base URL",
                "--base-url",
                Some(default_base_url(kind)),
            )?;
            config.put_provider(None, &name, Provider { kind, base_url })?;
            // A full flag line stays quiet; a prompted add offers the key.
            let key = if key || !flags_only && prompt::interactive() {
                prompt::secret("API key (empty for none)")?
            } else {
                String::new()
            };
            config.save()?;
            if !key.is_empty() {
                keys::set(&name, &key)?;
            }
            println!("provider {name} added");
        }
        ProviderAction::Edit {
            name,
            rename,
            kind,
            base_url,
            key,
        } => edit(&mut config, name, rename, kind, base_url, key)?,
        ProviderAction::Remove { name } => {
            let name = ask_provider(&config, name, "<NAME>", None)?;
            if !prompt::confirm(&format!("Remove provider {name} and its key?"), true)? {
                return Ok(ExitCode::SUCCESS);
            }
            config.remove_provider(&name)?;
            config.save()?;
            keys::delete(&name)?;
            println!("provider {name} removed");
        }
        ProviderAction::Key { name, remove } => {
            let name = ask_provider(&config, name, "<NAME>", None)?;
            if remove {
                keys::delete(&name)?;
                println!("key removed for {name}");
            } else {
                let key = prompt::secret(&format!("API key for {name}"))?;
                if key.is_empty() {
                    bail!("The key is empty, nothing stored");
                }
                keys::set(&name, &key)?;
                println!("key stored for {name}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Change a provider from its flags, or from prompts when none is given.
fn edit(
    config: &mut GlobalConfig,
    name: Option<String>,
    rename: Option<String>,
    kind: Option<Kind>,
    base_url: Option<String>,
    key: bool,
) -> Result<()> {
    let flags_given = rename.is_some() || kind.is_some() || base_url.is_some() || key;
    let name = ask_provider(config, name, "<NAME>", None)?;
    let current = config.providers.get(&name).cloned();
    let Some(current) = current else {
        bail!("no provider named {name}");
    };
    let (new_name, kind, base_url, key) = if flags_given || !prompt::interactive() {
        if !flags_given {
            bail!("Nothing to change: pass --rename, --kind, --base-url or --key");
        }
        let key = if key {
            prompt::secret("API key")?
        } else {
            String::new()
        };
        (
            rename.unwrap_or_else(|| name.clone()),
            kind.map_or(current.kind, ApiKind::from),
            base_url.unwrap_or(current.base_url),
            key,
        )
    } else {
        let new_name = prompt::text(None, "Name", "--rename", Some(&name))?;
        let kind = ask_kind(None, current.kind)?;
        let base_url = prompt::text(None, "Base URL", "--base-url", Some(&current.base_url))?;
        let key = if prompt::confirm("Replace the API key?", false)? {
            prompt::secret("API key")?
        } else {
            String::new()
        };
        (new_name, kind, base_url, key)
    };
    config.put_provider(Some(&name), &new_name, Provider { kind, base_url })?;
    config.save()?;
    if new_name != name {
        keys::rename(&name, &new_name)?;
    }
    if !key.is_empty() {
        keys::set(&new_name, &key)?;
    }
    println!("provider {new_name} saved");
    Ok(())
}

fn list(config: &GlobalConfig) {
    if config.providers.is_empty() {
        println!(
            "no providers, add one with `{} provider add`",
            Channel::current().stem()
        );
        return;
    }
    let width = config.providers.keys().map(String::len).max().unwrap_or(0);
    for (name, provider) in &config.providers {
        println!(
            "{name:width$}  {:9}  {}",
            kind_name(provider.kind),
            provider.base_url
        );
    }
}

/// `name` when given,
/// otherwise a pick among the configured providers,
/// starting on `current` when it names one.
pub fn ask_provider(
    config: &GlobalConfig,
    name: Option<String>,
    flag: &str,
    current: Option<&str>,
) -> Result<String> {
    if name.is_none() && config.providers.is_empty() {
        bail!(
            "no matching providers, add one with `{} provider add`",
            Channel::current().stem()
        );
    }
    let options: Vec<(String, String)> = config
        .providers
        .iter()
        .map(|(name, provider)| {
            (
                name.clone(),
                format!(
                    "{name} ({}, {})",
                    kind_name(provider.kind),
                    provider.base_url
                ),
            )
        })
        .collect();
    let default = current
        .and_then(|current| options.iter().position(|(name, _)| name == current))
        .unwrap_or(0);
    prompt::choose(name, "Provider", flag, &options, default)
}

fn ask_kind(kind: Option<ApiKind>, default: ApiKind) -> Result<ApiKind> {
    let options = [
        (
            ApiKind::OpenAi,
            "openai: POST /decisions (OpenAI, LM Studio)".to_string(),
        ),
        (
            ApiKind::SystemOne,
            "systemone: POST /systemone (OpenRouter, LM Studio, Liquid)".to_string(),
        ),
    ];
    let default = usize::from(default == ApiKind::SystemOne);
    prompt::choose(kind, "Kind", "--kind", &options, default)
}

const fn default_base_url(kind: ApiKind) -> &'static str {
    match kind {
        ApiKind::OpenAi => "https://api.openai.com/v1",
        ApiKind::SystemOne => "https://openrouter.ai/api/v1",
    }
}
