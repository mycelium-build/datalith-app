//! One module per Datalith command. `main` dispatches a parsed [`clap`]
//! subcommand here; a new command is one new module plus one new variant in
//! `main`'s `Command` enum.

pub mod model;
pub mod provider;
pub mod purpose;
pub mod search;
pub mod sort;
pub mod vectors;

pub use model::ModelArgs;
pub use provider::ProviderArgs;
pub use purpose::PurposeArgs;
pub use search::SearchArgs;
pub use sort::SortArgs;
pub use vectors::VectorsArgs;
