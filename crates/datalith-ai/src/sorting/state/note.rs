use std::path::Path;

use anyhow::Result;
use askama::Template;

use datalith_core::markdown::{extract_frontmatter, extract_signal_metadata};
use datalith_vault::path::file_title;

use crate::common::prompt::NoteView;

/// Longest displayed line in the note state, in characters.
const LINE_CHARS: usize = 128;

/// Well-known attachment/asset folder names skipped unless a purpose is declared.
const ASSET_FOLDER_NAMES: &[&str] = &["assets", "attachments", "images", "img", "media", "files"];

/// The state of one branch point: only the note being filed.
#[derive(Template)]
#[template(path = "sorting/state.md")]
pub(super) struct SortingState {
    pub(super) note: NoteView,
}

pub(super) fn is_asset_folder_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ASSET_FOLDER_NAMES.contains(&lower.as_str())
}

/// Read a note's title, selected frontmatter metadata, and first `max_lines` body lines.
pub(super) fn read_note_view(path: &Path, max_lines: usize) -> NoteView {
    let title = file_title(path);
    if max_lines == 0 {
        return NoteView {
            title,
            metadata: Vec::new(),
            lines: Vec::new(),
        };
    }
    let Ok(content) = datalith_vault::source::read_to_string(path) else {
        return NoteView {
            title,
            metadata: Vec::new(),
            lines: Vec::new(),
        };
    };

    let (frontmatter, body) = extract_frontmatter(&content);
    let metadata = frontmatter
        .as_deref()
        .map_or_default(extract_signal_metadata);

    let lines = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(max_lines)
        .map(|line| line.chars().take(LINE_CHARS).collect())
        .collect();

    NoteView {
        title,
        metadata,
        lines,
    }
}

/// First non-empty body line after any YAML frontmatter, capped to `max_chars`.
pub(super) fn first_meaningful_line(path: &Path, max_chars: usize) -> Option<String> {
    let view = read_note_view(path, 1);
    view.lines
        .into_iter()
        .next()
        .map(|line| line.chars().take(max_chars).collect())
}

/// Collapse runs of whitespace and newlines into single spaces.
pub(super) fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Vault-relative path using `/` separators, or `"."` for the vault root.
pub(super) fn vault_relative(path: &Path, vault_root: &Path) -> Result<String> {
    Ok(datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(path),
        datalith_vault::path::normalized_path(vault_root),
    )?
    .unwrap_or_else(|| ".".to_string()))
}

/// A stable sampling seed derived from the walk root and the note path.
pub(super) fn sampling_seed(root: &Path, note: &Path) -> u64 {
    let mut seed = fnv1a(root.to_string_lossy().as_bytes());
    seed = (seed ^ fnv1a(note.to_string_lossy().as_bytes())).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    seed
}

/// FNV-1a, for stable non-cryptographic hashing.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
