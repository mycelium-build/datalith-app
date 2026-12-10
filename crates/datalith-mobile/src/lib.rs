//! Datalith's mobile core, which the iOS and Android apps call through `UniFFI`.
//!
//! The core owns the rules, content, settings, strings and assets. Each app owns its screens,
//! navigation, presentation and animation, so nothing here describes a screen or remembers what
//! one shows. Bindings are generated from the built library by `scripts/mobile/build-core.sh`.
#![deny(warnings)]

mod documentation;
mod function;
mod palette;
mod text;

pub use documentation::{Note, open_documentation, start};
pub use function::Function;
pub use palette::{Palette, palette};
pub use text::{TextKey, text};

uniffi::setup_scaffolding!();
