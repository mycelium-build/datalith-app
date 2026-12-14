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
pub mod sorting;

pub use common::client::DECISION_TIMEOUT;
pub use common::client::RemoteModel;
pub use common::config::{
    AiConfig, ApiKind, Capability, GlobalConfig, Model, Overrides, Provider, SortingTable,
    VaultSortingConfig, keys,
};
pub use common::decision::{Choice, ChoiceOption, DecisionModel, Question};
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
