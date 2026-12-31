//! Datalith's mobile core, which the iOS and Android apps call through `UniFFI`.
//!
//! The core owns the rules, content, settings, strings and assets. Each app owns its screens,
//! navigation, presentation and animation, so nothing here describes a screen or remembers what
//! one shows. Bindings are generated from the built library by `scripts/mobile/build-core.sh`.
#![deny(warnings)]

// scripts/mobile/build-core.sh detects edits that preserve timestamps.
const _: Option<&str> = option_env!("DATALITH_MOBILE_INPUTS");

mod documentation;
mod palette;
mod text;

pub use documentation::{Note, open_documentation, start};
pub use palette::*;
pub use text::{TextKey, position_text, showing_text, text};

uniffi::setup_scaffolding!();

mod files;
mod tasks;
pub use documentation::{documentation_file, documentation_paths};
pub use files::{
    Entry, child_name, file_tree, has_refused_name_character, invalid_name_text, link_path,
};
pub use tasks::*;

mod storage;
pub use storage::{DocumentInfo, DocumentProvider, MobileVault, VaultError};

mod catalog;
pub use catalog::{
    IndexState, MobileCatalog, VerificationProgress, VerificationState, documentation_catalog,
};

mod draft;
pub use draft::*;

mod search;
pub use search::*;

mod operations;
pub use operations::{RecoveryCopy, Relocation, UndoOption, private_recovery_copies};

mod settings;
pub use settings::*;

mod structured;
pub use structured::*;

mod editing;
pub use editing::{
    ActiveStyles, EditorChange, LinkSuggestion, ListIndentation, NoteAction, NoteFormat,
    active_note_actions, active_styles, apply_note_action, continue_list, format_selection,
    indent_list, list_indentation, literal_matches, replace_all_literals,
};

mod bases;
pub use bases::*;

mod about;
pub use about::*;

mod incoming;
pub use incoming::*;

mod inbox;
pub use inbox::{InboxError, InboxSource, ensure_inbox_folders_toml, inbox_folders};
