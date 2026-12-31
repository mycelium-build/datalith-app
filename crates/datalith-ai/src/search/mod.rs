//! Semantic and hybrid vault search orchestration.
//!
//! Connects [`datalith_vault::VaultCatalog`] and its per-model vector databases to [`crate::AiClient`] / [`crate::EmbeddingModel`].

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};
use conv::{ConvUtil, RangeError};

use datalith_vault::VaultCatalog;
use datalith_vault::search::{SearchHit, SearchMode};
use datalith_vault::vectors::{
    DEFAULT_CHUNK_OVERLAP, SyncProgress, SyncStats, VectorStoreConfig, VectorStoreInfo, find_store,
    regen_store, store_id, sync_incremental,
};

use crate::common::client::{AiClient, EMBEDDING_TIMEOUT};
use crate::common::config::{ResolvedModel, SearchConfig, SearchSettings};
use crate::common::embedding::EmbeddingModel;

/// Deterministic vector DB identifier for `model`.
#[must_use]
pub fn active_store_id(model: &ResolvedModel) -> String {
    store_id(&model.provider_name, &model.model_id)
}

/// Inspect the vector DB matching `model` in `vault_root`, if present.
///
/// # Errors
///
/// Returns an error if the database file cannot be inspected.
pub fn active_store_info(
    vault_root: &Path,
    model: &ResolvedModel,
) -> Result<Option<VectorStoreInfo>> {
    find_store(vault_root, &model.provider_name, &model.model_id)
}

/// Build the default [`VectorStoreConfig`] derived from resolved [`SearchSettings`].
#[must_use]
pub fn default_store_config(settings: &SearchSettings) -> VectorStoreConfig {
    VectorStoreConfig {
        chunk_size: settings.default_chunk_size,
        chunk_overlap: DEFAULT_CHUNK_OVERLAP,
        requested_dimensions: settings.default_dimensions,
    }
    .normalized()
}

/// Run a text, semantic, or hybrid search against `catalog` using `config`.
///
/// - `SearchMode::Text` runs locally without requiring any embedding model.
/// - `SearchMode::Semantic` and `SearchMode::Hybrid` resolve the active embedding model,
///   pick its matching vector DB, embed `query` with that DB's `requested_dimensions`,
///   and return ranked hits.
///
/// # Errors
///
/// Returns an error when semantic/hybrid mode has no configured embedding model,
/// no built vector DB for that model, or the embedding call/query fails.
pub fn search_vault(
    catalog: &VaultCatalog,
    config: &SearchConfig,
    mode: SearchMode,
    query: &str,
    limit_override: Option<usize>,
    weight_override: Option<f64>,
) -> Result<Vec<SearchHit>> {
    let limit = limit_override.unwrap_or(config.settings.limit);
    let weight = weight_override.unwrap_or(config.settings.hybrid_weight);
    if mode == SearchMode::Text || (mode == SearchMode::Hybrid && weight <= 0.0) {
        return Ok(catalog.search_text(query, limit));
    }

    let model = config.require_model()?;
    let root = catalog.root();
    let Some(store_info) = active_store_info(&root, model)? else {
        bail!(
            "No vector database found for embedding model \"{}\" ({} / {}). \
             Build it in Settings → Search or run `datalith vectors regen`.",
            model.model_alias,
            model.provider_name,
            model.model_id
        );
    };
    let client = AiClient::new(model, EMBEDDING_TIMEOUT)?;
    search_vault_with_embedder(
        catalog,
        &store_info.store_id,
        store_info.requested_dimensions,
        mode,
        query,
        limit,
        weight,
        &client,
    )
}

/// [`search_vault`] with an explicit [`EmbeddingModel`], for unit tests and custom embedders.
///
/// # Errors
///
/// Returns an error when the embedder or vector query fails.
#[allow(clippy::too_many_arguments)]
pub fn search_vault_with_embedder(
    catalog: &VaultCatalog,
    id: &str,
    requested_dimensions: Option<usize>,
    mode: SearchMode,
    query: &str,
    limit: usize,
    hybrid_weight: f64,
    embedder: &dyn EmbeddingModel,
) -> Result<Vec<SearchHit>> {
    if mode == SearchMode::Text || (mode == SearchMode::Hybrid && hybrid_weight <= 0.0) {
        return Ok(catalog.search_text(query, limit));
    }
    let query_vector = embedder.embed(query, requested_dimensions)?;
    match mode {
        SearchMode::Text => Ok(catalog.search_text(query, limit)),
        SearchMode::Semantic => catalog.search_semantic(id, &query_vector, limit),
        SearchMode::Hybrid => {
            let weight: f32 = match hybrid_weight.approx_as::<f32>() {
                Ok(v) => v,
                Err(RangeError::PosOverflow(_)) => f32::MAX,
                Err(RangeError::NegOverflow(_)) => f32::MIN,
            };
            catalog.search_hybrid(id, query, &query_vector, weight, limit)
        }
    }
}

/// Incrementally synchronize the vector DB for `model` against `catalog`.
///
/// Pass `retry: false` when a user waits for the result.
///
/// # Errors
///
/// Returns an error when client setup, embedding calls, or DB writes fail.
pub fn sync_vault_vectors<P>(
    catalog: &VaultCatalog,
    model: &ResolvedModel,
    default_config: VectorStoreConfig,
    retry: bool,
    cancel: &AtomicBool,
    on_progress: P,
) -> Result<SyncStats>
where
    P: FnMut(SyncProgress) + Send,
{
    let client = AiClient::new(model, EMBEDDING_TIMEOUT)?;
    sync_incremental(
        catalog,
        &model.provider_name,
        &model.model_id,
        default_config,
        |inputs, dims| {
            if retry {
                client.embed_batch_with_retries(inputs, dims, cancel)
            } else {
                client.embed_batch(inputs, dims)
            }
        },
        cancel,
        on_progress,
    )
}

/// Atomically regenerate the vector DB for `model` with `store_config`.
///
/// # Errors
///
/// Returns an error when client setup, embedding calls, or DB rebuild fails.
pub fn regen_vault_vectors<P>(
    catalog: &VaultCatalog,
    model: &ResolvedModel,
    store_config: VectorStoreConfig,
    cancel: &AtomicBool,
    on_progress: P,
) -> Result<SyncStats>
where
    P: FnMut(SyncProgress) + Send,
{
    let client = AiClient::new(model, EMBEDDING_TIMEOUT)?;
    regen_store(
        catalog,
        &model.provider_name,
        &model.model_id,
        store_config,
        |inputs, dims| client.embed_batch_with_retries(inputs, dims, cancel),
        cancel,
        on_progress,
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::*;
    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};

    struct FakeEmbedder;

    impl EmbeddingModel for FakeEmbedder {
        fn embed_batch(&self, inputs: &[&str], dimensions: Option<usize>) -> Result<Vec<Vec<f32>>> {
            let dims = dimensions.unwrap_or(3).max(3);
            Ok(inputs
                .iter()
                .map(|text| {
                    let lower = text.to_lowercase();
                    let mut v = vec![0.05_f32; dims];
                    if lower.contains("ferris") || lower.contains("crab") || lower.contains("rust")
                    {
                        v[0] = 1.0;
                    }
                    if lower.contains("recipe") || lower.contains("soup") {
                        v[1] = 1.0;
                    }
                    v
                })
                .collect())
        }
    }

    fn markdown_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    #[test]
    fn text_semantic_and_hybrid_search_all_work_end_to_end() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-search-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Rust.md"),
            "# Rust\n\nSystems language with Ferris.",
        )
        .unwrap();
        fs::write(root.join("Soup.md"), "# Soup\n\nWarm tomato soup recipe.").unwrap();

        let catalog = VaultCatalog::open(&root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));
        let embedder = FakeEmbedder;
        let cancel = AtomicBool::new(false);

        let stats = regen_store(
            &catalog,
            "local",
            "fake-embed",
            VectorStoreConfig::default(),
            |inputs, dims| embedder.embed_batch(inputs, dims),
            &cancel,
            |_| {},
        )
        .unwrap();

        // Text search finds exact keyword "tomato"
        let text_hits = search_vault_with_embedder(
            &catalog,
            &stats.store_id,
            None,
            SearchMode::Text,
            "tomato",
            10,
            0.5,
            &embedder,
        )
        .unwrap();
        assert_eq!(text_hits.len(), 1);
        assert!(text_hits[0].path.ends_with("Soup.md"));

        // Semantic search finds Rust.md for conceptually related query "crab" (not in note text!)
        let sem_hits = search_vault_with_embedder(
            &catalog,
            &stats.store_id,
            None,
            SearchMode::Semantic,
            "crab",
            10,
            0.5,
            &embedder,
        )
        .unwrap();
        assert!(sem_hits[0].path.ends_with("Rust.md"));

        // Hybrid search combines both
        let hybrid_hits = search_vault_with_embedder(
            &catalog,
            &stats.store_id,
            None,
            SearchMode::Hybrid,
            "Ferris",
            10,
            0.5,
            &embedder,
        )
        .unwrap();
        assert!(hybrid_hits[0].path.ends_with("Rust.md"));

        let _ = fs::remove_dir_all(root);
    }
}
