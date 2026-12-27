//! AI features of Datalith.
//!
//! Everything the apps delegate to models lives in this crate.
//!
//! Layout:
//! - `common/` holds the plumbing every feature shares like provider configuration, API contracts, and clients
//! - each feature owns a folder of its own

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

pub mod common;
pub mod search;
pub mod sorting;

pub use common::client::{AiClient, DECISION_TIMEOUT, EMBEDDING_TIMEOUT};
pub use common::config::{
    ApiKind, AutoUpdateMode, Capability, DEFAULT_CHUNK_SIZE, DEFAULT_DEBOUNCE_SECS,
    DEFAULT_HYBRID_WEIGHT, DEFAULT_SEARCH_LIMIT, GlobalConfig, MAX_CHUNK_SIZE, MAX_DEBOUNCE_SECS,
    MAX_HYBRID_WEIGHT, MAX_SEARCH_LIMIT, MAX_VECTOR_DIMS, MIN_CHUNK_SIZE, MIN_DEBOUNCE_SECS,
    MIN_HYBRID_WEIGHT, MIN_SEARCH_LIMIT, MIN_VECTOR_DIMS, Model, Overrides, Provider,
    ResolvedModel, SearchConfig, SearchOverrides, SearchSettings, SearchTable, SortConfig,
    SortingTable, VaultSearchConfig, VaultSortingConfig, keys,
};
pub use common::decision::{Choice, ChoiceOption, DecisionModel, Question};
pub use common::embedding::EmbeddingModel;
pub use search::{
    active_store_id, active_store_info, default_store_config, regen_vault_vectors, search_vault,
    search_vault_with_embedder, sync_vault_vectors,
};
pub use sorting::apply::apply;
pub use sorting::purposes::{PurposeEntry, Purposes};
pub use sorting::walk::{
    BranchTrace, SortCandidate, SortOutcome, SortPlan, SortRequest, SortSettings, TraceOutcome,
    TraceStep, Undecided, UndecidedReason, sort_walk,
};
pub use sorting::walk::{
    DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN, DEFAULT_MAX_DEPTH, MAX_BRANCH_DEPTH,
    MAX_BRANCH_MARGIN, MAX_DEPTH, MIN_BRANCH_DEPTH, MIN_BRANCH_MARGIN, MIN_DEPTH,
};
pub use sorting::{collect_folder_notes, collect_unsorted_notes};
