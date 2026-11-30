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
    AiConfig, ApiKind, Capability, GlobalConfig, Model, Overrides, Provider, SortingTable, keys,
};
pub use common::decision::{Choice, ChoiceOption, DecisionModel, Question};
pub use sorting::apply::apply;
pub use sorting::purposes::Purposes;
pub use sorting::walk::{
    DEFAULT_MAX_DEPTH, DEFAULT_MIN_CONFIDENCE, DEFAULT_SAMPLE_CHILD, DEFAULT_SAMPLE_CURRENT,
    MAX_CONFIDENCE, MAX_DEPTH, MAX_SAMPLE, MIN_CONFIDENCE, MIN_DEPTH,
};
pub use sorting::walk::{
    Decision, SortOutcome, SortPlan, SortRequest, SortSettings, TraceOutcome, TraceStep, Undecided,
    UndecidedReason, sort_walk,
};
