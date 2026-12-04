//! Model: the named models of the providers, each with one capability.

use std::process::ExitCode;

use anyhow::{Result, bail};

use clap::{Args, Subcommand, ValueEnum};

use datalith_ai::{Capability, GlobalConfig, Model};

use super::provider::kind_name;
use crate::common::prompt;

/// The arguments of `datalith-cli model`.
#[derive(Args)]
pub struct ModelArgs {
    #[command(subcommand)]
    pub(crate) action: ModelAction,
}

/// What to do with models. Omitted options are asked on a terminal.
#[derive(Subcommand)]
pub enum ModelAction {
    /// List the models.
    List,
    /// Add a model.
    Add {
        /// The model's alias, the name features refer to.
        alias: Option<String>,
        /// The provider the model runs on.
        #[arg(long)]
        provider: Option<String>,
        /// The id the service knows the model by.
        #[arg(long)]
        id: Option<String>,
        /// What the model does.
        #[arg(long)]
        capability: Option<Cap>,
    },
    /// Change a model.
    Edit {
        /// The model to change.
        alias: Option<String>,
        /// A new alias; sorting follows.
        #[arg(long)]
        rename: Option<String>,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        capability: Option<Cap>,
    },
    /// Remove a model no feature uses.
    Remove {
        /// The model to remove.
        alias: Option<String>,
    },
}

/// What a model does.
#[derive(Clone, Copy, ValueEnum)]
pub enum Cap {
    /// Answers a choice among options; what sorting needs.
    Decision,
    Embedding,
    Llm,
}

impl From<Cap> for Capability {
    fn from(capability: Cap) -> Self {
        match capability {
            Cap::Decision => Self::Decision,
            Cap::Embedding => Self::Embedding,
            Cap::Llm => Self::Llm,
        }
    }
}

const fn capability_name(capability: Capability) -> &'static str {
    match capability {
        Capability::Decision => "decision",
        Capability::Embedding => "embedding",
        Capability::Llm => "llm",
    }
}

/// Run the model command.
///
/// # Errors
///
/// Returns an error when an edit breaks a registry rule,
/// a required value is missing outside a terminal, or the config file fails.
pub fn run(args: ModelArgs) -> Result<ExitCode> {
    let mut config = GlobalConfig::load()?;
    match args.action {
        ModelAction::List => list(&config),
        ModelAction::Add {
            alias,
            provider,
            id,
            capability,
        } => {
            let alias = prompt::text(alias, "Alias", "<ALIAS>", None)?;
            let provider = ask_provider(&config, provider, None)?;
            let model_id = prompt::text(id, "Model id", "--id", None)?;
            let capability =
                ask_capability(capability.map(Capability::from), Capability::Decision)?;
            config.put_model(
                None,
                &alias,
                Model {
                    provider,
                    model_id,
                    capability,
                },
            )?;
            config.save()?;
            println!("model {alias} added");
        }
        ModelAction::Edit {
            alias,
            rename,
            provider,
            id,
            capability,
        } => {
            let flags_given =
                rename.is_some() || provider.is_some() || id.is_some() || capability.is_some();
            let alias = ask_model(&config, alias)?;
            let Some(current) = config.models.get(&alias).cloned() else {
                bail!("no model named {alias}");
            };
            let (new_alias, model) = if flags_given || !prompt::interactive() {
                if !flags_given {
                    bail!("Nothing to change: pass --rename, --provider, --id or --capability");
                }
                (
                    rename.unwrap_or_else(|| alias.clone()),
                    Model {
                        provider: provider.unwrap_or(current.provider),
                        model_id: id.unwrap_or(current.model_id),
                        capability: capability.map_or(current.capability, Capability::from),
                    },
                )
            } else {
                let new_alias = prompt::text(None, "Alias", "--rename", Some(&alias))?;
                let provider = ask_provider(&config, None, Some(&current.provider))?;
                let model_id = prompt::text(None, "Model id", "--id", Some(&current.model_id))?;
                let capability = ask_capability(None, current.capability)?;
                (
                    new_alias,
                    Model {
                        provider,
                        model_id,
                        capability,
                    },
                )
            };
            config.put_model(Some(&alias), &new_alias, model)?;
            config.save()?;
            println!("model {new_alias} saved");
        }
        ModelAction::Remove { alias } => {
            let alias = ask_model(&config, alias)?;
            if !prompt::confirm(&format!("Remove model {alias}?"), true)? {
                return Ok(ExitCode::SUCCESS);
            }
            config.remove_model(&alias)?;
            config.save()?;
            println!("model {alias} removed");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn list(config: &GlobalConfig) {
    if config.models.is_empty() {
        println!("no models; add one with: datalith-cli model add");
        return;
    }
    let width = config.models.keys().map(String::len).max().unwrap_or(0);
    for (alias, model) in &config.models {
        let sorting = if config.sorting.model.as_deref() == Some(alias.as_str()) {
            "  (sorting)"
        } else {
            ""
        };
        println!(
            "{alias:width$}  {:9}  {} / {}{sorting}",
            capability_name(model.capability),
            model.provider,
            model.model_id
        );
    }
}

/// `alias` when given, otherwise a pick among the configured models.
pub fn ask_model(config: &GlobalConfig, alias: Option<String>) -> Result<String> {
    ask_model_where(config, alias, "<ALIAS>", |_| true)
}

/// `alias` when given, otherwise a pick among the models `keep` accepts.
pub fn ask_model_where(
    config: &GlobalConfig,
    alias: Option<String>,
    flag: &str,
    keep: impl Fn(&Model) -> bool,
) -> Result<String> {
    let options: Vec<(String, String)> = config
        .models
        .iter()
        .filter(|(_, model)| keep(model))
        .map(|(alias, model)| {
            (
                alias.clone(),
                format!("{alias} ({} / {})", model.provider, model.model_id),
            )
        })
        .collect();
    if alias.is_none() && options.is_empty() {
        bail!("no matching models; add one with: datalith-cli model add");
    }
    let current = config
        .sorting
        .model
        .as_ref()
        .and_then(|current| options.iter().position(|(alias, _)| alias == current))
        .unwrap_or(0);
    prompt::choose(alias, "Model", flag, &options, current)
}

fn ask_provider(
    config: &GlobalConfig,
    provider: Option<String>,
    current: Option<&str>,
) -> Result<String> {
    if provider.is_none() && config.providers.is_empty() {
        bail!("no providers; add one with: datalith-cli provider add");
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
    prompt::choose(provider, "Provider", "--provider", &options, default)
}

/// `capability` when given; otherwise asked on a terminal, `default` outside one.
fn ask_capability(capability: Option<Capability>, default: Capability) -> Result<Capability> {
    if capability.is_none() && !prompt::interactive() {
        return Ok(default);
    }
    let options = [
        (
            Capability::Decision,
            "decision: answers a choice, what sorting needs".to_string(),
        ),
        (Capability::Embedding, "embedding".to_string()),
        (Capability::Llm, "llm".to_string()),
    ];
    let default = options
        .iter()
        .position(|(capability, _)| *capability == default)
        .unwrap_or(0);
    prompt::choose(capability, "Capability", "--capability", &options, default)
}
