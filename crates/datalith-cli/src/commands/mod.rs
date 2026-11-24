//! One module per Datalith command. `main` dispatches a parsed [`clap`]
//! subcommand here; a new command is one new module plus one new variant in
//! `main`'s `Command` enum.

pub mod sort;

pub use sort::SortArgs;
