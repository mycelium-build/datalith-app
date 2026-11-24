//! Note sorter
//!
//! A decision model walks the vault's folder tree one branch point at a time.
//! At each step it scores walker-enumerated options:
//! - keep the note in the current folder
//! - or move down into one listed child.

pub mod apply;
pub mod purposes;
pub mod state;
pub mod walk;
