//! Search: query a vault with full-text, hybrid, or semantic search, or configure defaults.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};

use datalith_ai::{
    AutoUpdateMode, Capability, DEFAULT_DEBOUNCE_SECS, DEFAULT_HYBRID_WEIGHT, DEFAULT_SEARCH_LIMIT,
    GlobalConfig, SearchConfig, SearchOverrides, active_store_info, default_store_config,
    search_vault, sync_vault_vectors,
};
use datalith_vault::path::relative_display;
use datalith_vault::search::{SearchHit, SearchMode};

use super::model::ask_model_where;
use crate::common::{prompt, vault};

/// The arguments of `datalith search`.
#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct SearchArgs {
    #[command(subcommand)]
    pub(crate) command: Option<SearchCommand>,
    /// The search query text, asked on a terminal when omitted.
    pub(crate) query: Option<String>,
    /// Search strategy: text (default), hybrid, or semantic.
    #[arg(long, value_enum, default_value_t = CliSearchMode::Text)]
    pub(crate) mode: CliSearchMode,
    /// Hybrid semantic weight (`0.0` = full text, `1.0` = full semantic).
    #[arg(long)]
    pub(crate) weight: Option<f64>,
    /// Maximum number of results to return (defaults to configured limit, default 25).
    #[arg(long)]
    pub(crate) limit: Option<usize>,
    /// Embedding model alias to use for hybrid/semantic search, overriding config.
    #[arg(long)]
    pub(crate) model: Option<String>,
    /// Vault directory to search inside. Default: the current folder.
    #[arg(long)]
    pub(crate) root: Option<PathBuf>,
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub(crate) json: bool,
}

/// The search configuration subcommand.
#[derive(Subcommand)]
pub enum SearchCommand {
    /// Set search defaults (embedding model, limit, hybrid weight, auto-update).
    Config {
        /// The embedding model alias semantic & hybrid search use.
        #[arg(long)]
        model: Option<String>,
        /// Default maximum number of results (`1..=500`).
        #[arg(long)]
        limit: Option<usize>,
        /// Default hybrid semantic weight (`0.0` = full text, `1.0` = full semantic).
        #[arg(long)]
        weight: Option<f64>,
        /// How the active vector database updates automatically.
        #[arg(long, value_enum)]
        auto_update: Option<CliAutoUpdate>,
        /// Debounce delay in seconds for automatic vector updates (`5..=3600`).
        #[arg(long)]
        debounce: Option<u64>,
    },
}

/// Search mode flag values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliSearchMode {
    Text,
    Hybrid,
    Semantic,
}

impl From<CliSearchMode> for SearchMode {
    fn from(mode: CliSearchMode) -> Self {
        match mode {
            CliSearchMode::Text => Self::Text,
            CliSearchMode::Hybrid => Self::Hybrid,
            CliSearchMode::Semantic => Self::Semantic,
        }
    }
}

const fn mode_name(mode: SearchMode) -> &'static str {
    match mode {
        SearchMode::Text => "text",
        SearchMode::Hybrid => "hybrid",
        SearchMode::Semantic => "semantic",
    }
}

/// Auto-update mode flag values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliAutoUpdate {
    Debounced,
    Manual,
}

impl From<CliAutoUpdate> for AutoUpdateMode {
    fn from(mode: CliAutoUpdate) -> Self {
        match mode {
            CliAutoUpdate::Debounced => Self::Debounced,
            CliAutoUpdate::Manual => Self::Manual,
        }
    }
}

/// Run the search command or `search config`.
///
/// # Errors
///
/// Returns an error when outside a vault, config is invalid, or vector search fails.
pub fn run(args: SearchArgs) -> Result<ExitCode> {
    let SearchArgs {
        command,
        query,
        mode,
        weight,
        limit,
        model,
        root,
        json,
    } = args;
    if let Some(SearchCommand::Config {
        model,
        limit,
        weight,
        auto_update,
        debounce,
    }) = command
    {
        return configure(model, limit, weight, auto_update, debounce);
    }

    let search_mode: SearchMode = mode.into();
    if weight.is_some() && search_mode != SearchMode::Hybrid {
        bail!("--weight can only be used with --mode hybrid");
    }

    let query = prompt::text(query, "Search query", "<QUERY>", None)?;
    if query.is_empty() {
        bail!("Search query cannot be empty");
    }

    let search_root = root.unwrap_or_else(|| PathBuf::from("."));
    let Some(vault_root) = vault::discover_vault(&search_root) else {
        bail!(
            "{} is inside no Datalith vault (no {} folder found by walking up). \
             Open the folder in Datalith once, or search from inside an existing vault",
            search_root.display(),
            datalith_vault::DATALITH_DIR_NAME
        );
    };
    let catalog = vault::open_catalog(&vault_root)?;

    let overrides = SearchOverrides {
        model,
        limit,
        hybrid_weight: weight,
    };
    let config = SearchConfig::load(Some(&vault_root), &overrides)?;
    let effective_limit = config.settings.limit;
    let effective_weight = config.settings.hybrid_weight;

    // For semantic/hybrid modes, incrementally sync the active vector DB if auto-update is enabled and the store already exists.
    // A sync failure warns and falls back to querying the existing DB.
    if search_mode != SearchMode::Text
        && !(search_mode == SearchMode::Hybrid && effective_weight <= 0.0)
        && config.settings.auto_update == AutoUpdateMode::Debounced
    {
        let resolved = config.require_model()?;
        if active_store_info(&vault_root, resolved)?.is_some() {
            let cancel = AtomicBool::new(false);
            if let Err(error) = sync_vault_vectors(
                &catalog,
                resolved,
                default_store_config(&config.settings),
                false,
                &cancel,
                |_| {},
            ) && !json
            {
                eprintln!("warning: could not update vector DB before search: {error}");
            }
        }
    }

    let hits = search_vault(&catalog, &config, search_mode, &query, None, None)?;
    print_results(
        &vault_root,
        search_mode,
        &query,
        effective_limit,
        (search_mode == SearchMode::Hybrid).then_some(effective_weight),
        config.model.as_ref().map(|m| m.model_alias.as_str()),
        &hits,
        json,
    )?;
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
fn print_results(
    vault_root: &Path,
    mode: SearchMode,
    query: &str,
    limit: usize,
    weight: Option<f64>,
    model: Option<&str>,
    hits: &[SearchHit],
    json: bool,
) -> Result<()> {
    if json {
        let payload = serde_json::json!({
            "mode": mode_name(mode),
            "query": query,
            "limit": limit,
            "model": if mode == SearchMode::Text { None } else { model },
            "weight": weight,
            "hits": hits.iter().map(|hit| {
                let rel = relative_display(&hit.path, vault_root);
                serde_json::json!({
                    "path": rel,
                    "score": hit.score,
                    "snippet": hit.snippet,
                })
            }).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    if hits.is_empty() {
        println!("no matches");
        return Ok(());
    }
    for hit in hits {
        let rel = relative_display(&hit.path, vault_root);
        println!("{:.2}  {rel}", hit.score);
        if !hit.snippet.is_empty() {
            println!("      {}", hit.snippet);
        }
    }
    Ok(())
}

/// Save search defaults to `[search]` in `ai.toml`.
fn configure(
    model: Option<String>,
    limit: Option<usize>,
    weight: Option<f64>,
    auto_update: Option<CliAutoUpdate>,
    debounce: Option<u64>,
) -> Result<ExitCode> {
    let mut config = GlobalConfig::load()?;
    let ask = model.is_none()
        && limit.is_none()
        && weight.is_none()
        && auto_update.is_none()
        && debounce.is_none();
    if ask && !prompt::interactive() {
        bail!("Nothing to change: pass --model, --limit, --weight, --auto-update, or --debounce");
    }
    if ask || model.is_some() {
        let has_embedding_models = config
            .models
            .values()
            .any(|m| m.capability == Capability::Embedding);
        if model.is_some() || has_embedding_models {
            let chosen = ask_model_where(
                &config,
                model,
                "--model",
                config.search.model.as_deref(),
                |m| m.capability == Capability::Embedding,
            )?;
            config.set_search_model(Some(&chosen))?;
        }
    }
    if ask || limit.is_some() {
        let value = if let Some(value) = limit {
            value
        } else {
            let current = config
                .search
                .limit
                .unwrap_or(DEFAULT_SEARCH_LIMIT)
                .to_string();
            let raw = prompt::text(None, "Result limit (1..=500)", "--limit", Some(&current))?;
            raw.parse()
                .with_context(|| format!("{raw} is not a whole number"))?
        };
        config.set_search_limit(value)?;
    }
    if ask || weight.is_some() {
        let value = if let Some(value) = weight {
            value
        } else {
            let current = config
                .search
                .hybrid_weight
                .unwrap_or(DEFAULT_HYBRID_WEIGHT)
                .to_string();
            let raw = prompt::text(
                None,
                "Hybrid weight (0.0 = text, 1.0 = semantic)",
                "--weight",
                Some(&current),
            )?;
            raw.parse()
                .with_context(|| format!("{raw} is not a number"))?
        };
        config.set_hybrid_weight(value)?;
    }
    if ask || auto_update.is_some() {
        let chosen = ask_auto_update(auto_update, config.search.auto_update.unwrap_or_default())?;
        config.set_auto_update(chosen);
    }
    if ask || debounce.is_some() {
        let default_debounce = config.search.debounce_secs.unwrap_or(DEFAULT_DEBOUNCE_SECS);
        let value = ask_number(
            debounce,
            "Debounce delay in seconds (5..=3600)",
            "--debounce",
            &default_debounce,
        )?;
        config.set_debounce_secs(value)?;
    }
    config.save()?;
    println!("search settings saved");
    Ok(ExitCode::SUCCESS)
}

fn ask_auto_update(
    value: Option<CliAutoUpdate>,
    current: AutoUpdateMode,
) -> Result<AutoUpdateMode> {
    if let Some(value) = value {
        return Ok(value.into());
    }
    let options = [
        (
            AutoUpdateMode::Debounced,
            "debounced: sync on startup and after edits".to_string(),
        ),
        (
            AutoUpdateMode::Manual,
            "manual: only update when explicitly triggered".to_string(),
        ),
    ];
    let default = usize::from(current == AutoUpdateMode::Manual);
    prompt::choose(None, "Auto-update mode", "--auto-update", &options, default)
}

fn ask_number<T>(value: Option<T>, label: &str, flag: &str, default: &T) -> Result<T>
where
    T: std::str::FromStr + ToString,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    if let Some(value) = value {
        return Ok(value);
    }
    let current = default.to_string();
    let raw = prompt::text(None, label, flag, Some(&current))?;
    raw.parse()
        .with_context(|| format!("{raw} is not a valid number"))
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Harness {
        #[command(flatten)]
        args: SearchArgs,
    }

    #[test]
    fn parses_search_query_and_config_flags() {
        let text = Harness::try_parse_from(["search", "rust"]).unwrap();
        assert_eq!(text.args.query.as_deref(), Some("rust"));
        assert_eq!(text.args.mode, CliSearchMode::Text);
        assert_eq!(text.args.limit, None);

        let hybrid = Harness::try_parse_from([
            "search",
            "ownership",
            "--mode",
            "hybrid",
            "--weight",
            "0.7",
            "--limit",
            "10",
            "--json",
        ])
        .unwrap();
        assert_eq!(hybrid.args.mode, CliSearchMode::Hybrid);
        assert_eq!(hybrid.args.weight, Some(0.7));
        assert_eq!(hybrid.args.limit, Some(10));
        assert!(hybrid.args.json);

        let cfg = Harness::try_parse_from([
            "search",
            "config",
            "--model",
            "nomic",
            "--limit",
            "40",
            "--weight",
            "0.6",
            "--auto-update",
            "manual",
            "--debounce",
            "90",
        ])
        .unwrap();
        assert!(matches!(
            cfg.args.command,
            Some(SearchCommand::Config { .. })
        ));
    }
}
