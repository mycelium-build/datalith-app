//! Vectors: list, regenerate, and delete per-model vault vector databases.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};

use datalith_ai::{
    Capability, GlobalConfig, MAX_VECTOR_DIMS, MIN_VECTOR_DIMS, ResolvedModel, SearchConfig,
    SearchOverrides, active_store_id, default_store_config, regen_vault_vectors,
};
use datalith_vault::vectors::{
    VectorStoreInfo, delete_all_stores, delete_store, find_store_by_id, list_stores,
};

use crate::common::{prompt, vault};

/// The arguments of `datalith vectors`.
#[derive(Args)]
pub struct VectorsArgs {
    #[command(subcommand)]
    pub(crate) action: VectorsAction,
}

/// Operations on a vault's vector databases.
#[derive(Subcommand)]
pub enum VectorsAction {
    /// List every vector database in the vault.
    List {
        /// Vault directory. Default: the current folder.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Regenerate a vector database (defaults to the current active embedding model).
    Regen {
        /// Vector DB id to regenerate (defaults to the currently configured embedding model).
        id: Option<String>,
        /// Vector dimensions when creating a new DB (`auto` or positive integer, e.g. `512`).
        #[arg(long)]
        dims: Option<String>,
        /// Chunk size in characters (`200..=32000`).
        #[arg(long)]
        chunk_size: Option<usize>,
        /// Chunk overlap in characters.
        #[arg(long)]
        chunk_overlap: Option<usize>,
        /// Vault directory. Default: the current folder.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Delete one vector database (defaults to the current active model) or all with `--all`.
    Delete {
        /// Vector DB id to delete (defaults to the currently configured embedding model).
        id: Option<String>,
        /// Delete every vector database in this vault.
        #[arg(long, conflicts_with = "id")]
        all: bool,
        /// Skip the interactive confirmation prompt.
        #[arg(long)]
        yes: bool,
        /// Vault directory. Default: the current folder.
        #[arg(long)]
        root: Option<PathBuf>,
    },
}

/// Run the vectors command.
///
/// # Errors
///
/// Returns an error when outside a vault, config is invalid, or DB operations fail.
pub fn run(args: VectorsArgs) -> Result<ExitCode> {
    match args.action {
        VectorsAction::List { root, json } => run_list(root, json),
        VectorsAction::Regen {
            id,
            dims,
            chunk_size,
            chunk_overlap,
            root,
            json,
        } => run_regen(
            id.as_deref(),
            dims.as_deref(),
            chunk_size,
            chunk_overlap,
            root,
            json,
        ),
        VectorsAction::Delete { id, all, yes, root } => run_delete(id, all, yes, root),
    }
}

fn resolve_vault_root(root: Option<PathBuf>) -> Result<PathBuf> {
    let dir = root.unwrap_or_else(|| PathBuf::from("."));
    let Some(vault_root) = vault::discover_vault(&dir) else {
        bail!(
            "{} is inside no Datalith vault (no {} folder found by walking up).",
            dir.display(),
            datalith_vault::DATALITH_DIR_NAME
        );
    };
    Ok(vault_root)
}

fn run_list(root: Option<PathBuf>, json: bool) -> Result<ExitCode> {
    let vault_root = resolve_vault_root(root)?;
    let _catalog = vault::open_catalog(&vault_root)?;
    let stores = list_stores(&vault_root)?;
    let active_id = SearchConfig::load(Some(&vault_root), &SearchOverrides::default())
        .ok()
        .and_then(|cfg| cfg.model.map(|model| active_store_id(&model)));

    if json {
        let items: Vec<_> = stores
            .iter()
            .map(|info| {
                serde_json::json!({
                    "id": info.store_id,
                    "provider": info.provider,
                    "model_id": info.model_id,
                    "requested_dimensions": info.requested_dimensions,
                    "dimensions": info.dimensions,
                    "chunk_size": info.chunk_size,
                    "chunk_overlap": info.chunk_overlap,
                    "documents": info.document_count,
                    "chunks": info.chunk_count,
                    "size_bytes": info.size_bytes,
                    "active": active_id.as_deref() == Some(info.store_id.as_str()),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(ExitCode::SUCCESS);
    }

    if stores.is_empty() {
        println!("no vector databases in this vault (run `datalith vectors regen` to build one)");
        return Ok(ExitCode::SUCCESS);
    }

    let id_width = stores.iter().map(|s| s.store_id.len()).max().unwrap_or(0);
    for info in &stores {
        let active = if active_id.as_deref() == Some(info.store_id.as_str()) {
            "  (active)"
        } else {
            ""
        };
        let dims = format_dims(info);
        println!(
            "{:id_width$}  {} / {}  dims={dims}  chunk={}  notes={}  chunks={}  {}{active}",
            info.store_id,
            info.provider,
            info.model_id,
            info.chunk_size,
            info.document_count,
            info.chunk_count,
            format_bytes(info.size_bytes),
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_regen(
    id: Option<&str>,
    dims: Option<&str>,
    chunk_size: Option<usize>,
    chunk_overlap: Option<usize>,
    root: Option<PathBuf>,
    json: bool,
) -> Result<ExitCode> {
    let vault_root = resolve_vault_root(root)?;
    let catalog = vault::open_catalog(&vault_root)?;
    let search_config = SearchConfig::load(Some(&vault_root), &SearchOverrides::default())?;
    let (model, existing_info) = resolve_target_model(&vault_root, id, &search_config)?;

    let requested_dims = dims.map(parse_dims_flag).transpose()?;
    if let (Some(info), Some(requested)) = (&existing_info, requested_dims) {
        ensure_same_dims(info, requested)?;
    }

    let mut store_config = existing_info.map_or_else(
        || default_store_config(&search_config.settings),
        |info| info.config(),
    );
    if let Some(requested) = requested_dims {
        store_config.requested_dimensions = requested;
    }
    if let Some(size) = chunk_size {
        store_config.chunk_size = size;
    }
    if let Some(overlap) = chunk_overlap {
        store_config.chunk_overlap = overlap;
    }
    store_config = store_config.normalized();

    let cancel = AtomicBool::new(false);
    let stats = regen_vault_vectors(&catalog, &model, store_config, &cancel, |progress| {
        if !json && progress.total > 0 {
            eprintln!("embedding {}/{} notes…", progress.done, progress.total);
        }
    })?;

    if json {
        let payload = serde_json::json!({
            "id": stats.store_id,
            "provider": model.provider_name,
            "model_id": model.model_id,
            "requested_dimensions": store_config.requested_dimensions,
            "dimensions": stats.dimensions,
            "chunk_size": store_config.chunk_size,
            "chunk_overlap": store_config.chunk_overlap,
            "indexed": stats.indexed,
            "rejected": stats.rejected,
            "chunks": stats.chunks,
            "cancelled": stats.cancelled,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!(
            "regenerated {} ({} notes, {} rejected, {} chunks, dims={}, chunk={})",
            stats.store_id,
            stats.indexed,
            stats.rejected,
            stats.chunks,
            stats.dimensions,
            store_config.chunk_size
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_delete(id: Option<String>, all: bool, yes: bool, root: Option<PathBuf>) -> Result<ExitCode> {
    let vault_root = resolve_vault_root(root)?;
    let _catalog = vault::open_catalog(&vault_root)?;

    if all {
        let stores = list_stores(&vault_root)?;
        if stores.is_empty() {
            println!("no vector databases to delete");
            return Ok(ExitCode::SUCCESS);
        }
        if !yes
            && !prompt::confirm(
                &format!(
                    "Delete all {} vector database(s) in this vault?",
                    stores.len()
                ),
                false,
            )?
        {
            return Ok(ExitCode::SUCCESS);
        }
        let removed = delete_all_stores(&vault_root)?;
        println!("deleted {removed} vector database(s)");
        return Ok(ExitCode::SUCCESS);
    }

    let target_id = if let Some(id) = id {
        id
    } else {
        let config = SearchConfig::load(Some(&vault_root), &SearchOverrides::default())?;
        let model = config.require_model()?;
        active_store_id(model)
    };
    if !yes && !prompt::confirm(&format!("Delete vector database {target_id}?"), false)? {
        return Ok(ExitCode::SUCCESS);
    }
    if delete_store(&vault_root, &target_id)? {
        println!("vector database {target_id} deleted");
    } else {
        bail!("no vector database named {target_id}");
    }
    Ok(ExitCode::SUCCESS)
}

fn resolve_target_model(
    vault_root: &Path,
    id: Option<&str>,
    search_config: &SearchConfig,
) -> Result<(ResolvedModel, Option<VectorStoreInfo>)> {
    let Some(id) = id else {
        let model = search_config.require_model()?.clone();
        let existing = find_store_by_id(vault_root, &active_store_id(&model))?;
        return Ok((model, existing));
    };

    let Some(info) = find_store_by_id(vault_root, id)? else {
        bail!("no vector database named {id}");
    };
    let global = GlobalConfig::load()?;
    let matching = global
        .models
        .iter()
        .find(|(_, model)| {
            model.capability == Capability::Embedding
                && model.provider == info.provider
                && model.model_id == info.model_id
        })
        .and_then(|(alias, model)| {
            global
                .providers
                .get(&model.provider)
                .map(|provider| ResolvedModel {
                    provider_name: model.provider.clone(),
                    provider: provider.clone(),
                    model_alias: alias.clone(),
                    model_id: model.model_id.clone(),
                    capability: model.capability,
                })
        });
    let Some(model) = matching else {
        bail!(
            "vector database {id} belongs to {} / {}, which is not configured as an embedding model",
            info.provider,
            info.model_id
        );
    };
    Ok((model, Some(info)))
}

fn ensure_same_dims(info: &VectorStoreInfo, requested: Option<usize>) -> Result<()> {
    ensure!(
        requested == info.requested_dimensions,
        "vector dimensions are fixed after creation ({}); delete the database first with `datalith vectors delete {}` and rebuild",
        info.store_id,
        info.store_id
    );
    Ok(())
}

fn parse_dims_flag(raw: &str) -> Result<Option<usize>> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let parsed: usize = trimmed
        .parse()
        .with_context(|| format!("--dims must be `auto` or a whole number, got {raw:?}"))?;
    ensure!(
        (MIN_VECTOR_DIMS..=MAX_VECTOR_DIMS).contains(&parsed),
        "--dims must be between {MIN_VECTOR_DIMS} and {MAX_VECTOR_DIMS}"
    );
    Ok(Some(parsed))
}

fn format_dims(info: &VectorStoreInfo) -> String {
    match (info.requested_dimensions, info.dimensions) {
        (None, 0) => "auto".to_string(),
        (None, actual) => format!("{actual} (auto)"),
        (Some(req), _) => req.to_string(),
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB {
        let whole = bytes / MIB;
        let tenths = (bytes % MIB).saturating_mul(10) / MIB;
        format!("{whole}.{tenths} MiB")
    } else if bytes >= KIB {
        let whole = bytes / KIB;
        format!("{whole} KiB")
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Harness {
        #[command(flatten)]
        args: VectorsArgs,
    }

    #[test]
    fn a_regeneration_accepts_only_the_dimensions_of_the_database() {
        let info = VectorStoreInfo {
            store_id: "example".into(),
            provider: "local".into(),
            model_id: "example".into(),
            requested_dimensions: Some(512),
            dimensions: 512,
            chunk_size: 1500,
            chunk_overlap: 0,
            document_count: 0,
            chunk_count: 0,
            size_bytes: 0,
            created_ns: 0,
            updated_ns: 0,
        };
        assert!(ensure_same_dims(&info, Some(512)).is_ok());
        assert!(ensure_same_dims(&info, Some(256)).is_err());
        assert!(ensure_same_dims(&info, None).is_err());
    }

    #[test]
    fn parses_vectors_subcommands_and_dims_flag() {
        assert!(Harness::try_parse_from(["vectors", "list", "--json"]).is_ok());
        assert!(
            Harness::try_parse_from([
                "vectors",
                "regen",
                "nomic-1234abcd",
                "--dims",
                "512",
                "--chunk-size",
                "1200"
            ])
            .is_ok()
        );
        assert!(Harness::try_parse_from(["vectors", "delete", "--all", "--yes"]).is_ok());

        assert_eq!(parse_dims_flag("auto").unwrap(), None);
        assert_eq!(parse_dims_flag("AUTO").unwrap(), None);
        assert_eq!(parse_dims_flag("512").unwrap(), Some(512));
        assert!(parse_dims_flag("0").is_err());
        assert!(parse_dims_flag("abc").is_err());
    }
}
