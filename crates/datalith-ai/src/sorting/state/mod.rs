//! State assembly:
//! what the decision model sees at one branch point.

mod note;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use askama::Template;
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use datalith_vault::VaultCatalog;
use datalith_vault::path::file_title;

use self::note::{
    SortingState, collapse_whitespace, first_meaningful_line, is_asset_folder_name, read_note_view,
    sampling_seed, vault_relative,
};
use crate::common::decision::{ChoiceOption, Question};
use crate::sorting::purposes::Purposes;

/// The id of the sorting question, matched against the model's answer.
pub const QUESTION_ID: &str = "sort";

/// Lines of the note to sort shown to the model.
const NOTE_LINES: usize = 64;

/// Longest one-line preview for a leaf folder without purpose or subfolders.
const PREVIEW_CHARS: usize = 128;

/// Soft character budget for the 2-level subfolder summary inside one option.
const SUBTREE_CHAR_BUDGET: usize = 512;

/// Maximum direct note titles listed inside one folder option.
const MAX_NOTE_TITLES: usize = 8;

/// Maximum leaf-folder one-line previews when no purpose or subfolders exist.
const MAX_LEAF_PREVIEWS: usize = 4;

/// Maximum directory depth scanned when checking whether a non-empty folder holds searchable notes.
const SEARCHABLE_SCAN_DEPTH: usize = 8;

/// The instruction every branch point carries:
/// concise, decision-native, with no chat-style formatting instructions.
const INSTRUCTIONS: &str = include_str!("../../../templates/sorting/instructions.md");

/// One candidate destination offered to the decision model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// Option id sent to the model (`stay`, `enter:<child>`, or vault-relative folder path).
    pub(crate) id: String,
    /// Vault-relative path of the destination folder (`"."` for vault root).
    pub(crate) folder: PathBuf,
    /// Inline criteria description shown to the model.
    pub(crate) description: String,
}

/// Immutable context shared across every branch step of one walk:
/// renders the note state once and holds folder-describing parameters.
pub(crate) struct StateContext<'a> {
    catalog: &'a VaultCatalog,
    vault_root: PathBuf,
    purposes: &'a Purposes,
    note: &'a Path,
    source_dir: Option<&'a Path>,
    seed: u64,
    instructions: String,
    note_state: String,
}

impl<'a> StateContext<'a> {
    /// Prepare walk-wide state for sorting `note` under `root`.
    ///
    /// # Errors
    ///
    /// Returns an error when the note state template fails to render.
    pub(crate) fn new(
        catalog: &'a VaultCatalog,
        root: &Path,
        purposes: &'a Purposes,
        note: &'a Path,
        extra_instructions: Option<&str>,
    ) -> Result<Self> {
        let note_state = SortingState {
            note: read_note_view(note, NOTE_LINES),
        }
        .render()
        .context("Failed to render the sorting state")?;
        let base_instructions = INSTRUCTIONS.trim();
        let instructions = extra_instructions
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || base_instructions.to_string(),
                |extra| format!("{base_instructions}\n\n{extra}"),
            );

        Ok(Self {
            catalog,
            vault_root: catalog.root(),
            purposes,
            note,
            source_dir: note.parent(),
            seed: sampling_seed(root, note),
            instructions,
            note_state,
        })
    }

    /// Build the candidate list at branch point `current`:
    /// eligible child folders (`enter:<child>`) followed by optional `stay`.
    ///
    /// # Errors
    ///
    /// Returns an error when `current` cannot be listed or relativized to `vault_root`.
    pub(crate) fn branch_candidates(&self, current: &Path) -> Result<Vec<Candidate>> {
        let children = self.eligible_child_folders(current)?;
        let mut candidates = Vec::with_capacity(children.len().saturating_add(1));

        for child in &children {
            let child_path = current.join(child);
            let rel = self.vault_relative(&child_path)?;
            let description = self.describe_folder(&child_path, child, &rel);
            candidates.push(Candidate {
                id: format!("enter:{child}"),
                folder: PathBuf::from(rel),
                description,
            });
        }

        let rel_current = self.vault_relative(current)?;
        let at_source = self.source_dir.is_some_and(|parent| parent == current);
        let omit_stay = !children.is_empty()
            && (self.purposes.is_inbox(&rel_current) || (at_source && rel_current == "."));

        if !omit_stay {
            let description = self.describe_stay(current, &rel_current, !children.is_empty());
            candidates.push(Candidate {
                id: "stay".to_string(),
                folder: PathBuf::from(rel_current),
                description,
            });
        }

        Ok(candidates)
    }

    /// Build a candidate for any folder path (used when comparing settled branch leaves).
    ///
    /// # Errors
    ///
    /// Returns an error when `folder` cannot be relativized to `vault_root`.
    pub(crate) fn folder_candidate(&self, folder: &Path) -> Result<Candidate> {
        let rel = self.vault_relative(folder)?;
        let description = self.describe_folder(folder, &rel, &rel);
        Ok(Candidate {
            id: rel.clone(),
            folder: PathBuf::from(rel),
            description,
        })
    }

    /// Turn a slice of candidates into a decision-model [`Question`].
    pub(crate) fn question(&self, candidates: &[Candidate]) -> Question {
        Question {
            id: QUESTION_ID.to_string(),
            instructions: self.instructions.clone(),
            state: self.note_state.clone(),
            options: candidates
                .iter()
                .map(|candidate| ChoiceOption {
                    id: candidate.id.clone(),
                    description: candidate.description.clone(),
                })
                .collect(),
        }
    }

    /// Vault-relative path using `/` separators, or `"."` for the vault root.
    ///
    /// # Errors
    ///
    /// Returns an error when `path` cannot be relativized to `vault_root`.
    pub(crate) fn vault_relative(&self, path: &Path) -> Result<String> {
        vault_relative(path, &self.vault_root)
    }

    /// Build an inline `criteria` description for a candidate folder:
    /// display label, declared purpose, 2-level budgeted subfolder tree, and compact note titles.
    fn describe_folder(&self, folder: &Path, label: &str, rel: &str) -> String {
        let mut parts: Vec<String> = vec![label.to_string()];

        let purpose = self.purposes.text(rel).map(collapse_whitespace);
        if let Some(text) = &purpose
            && !text.is_empty()
        {
            parts.push(text.clone());
        }

        let subfolders = self.eligible_child_folders(folder).unwrap_or_default();
        if !subfolders.is_empty() {
            let summary = self.format_subtree_summary(folder, &subfolders, SUBTREE_CHAR_BUDGET);
            if !summary.is_empty() {
                parts.push(format!("Subfolders: {summary}"));
            }
        }

        let titles = self.sampled_titles(folder);
        if !titles.is_empty() {
            parts.push(format!("Notes: {}", titles.join(", ")));
        }
        if subfolders.is_empty() && purpose.is_none() {
            let previews = self.leaf_previews(folder);
            if !previews.is_empty() {
                parts.push(format!("Examples: {}", previews.join(" | ")));
            }
        }

        parts.join(". ")
    }

    /// Build the fallback description for `stay` at `current`.
    ///
    /// When subfolders exist, broad parent purposes are omitted
    /// so they do not cannibalize more specific child folders.
    fn describe_stay(&self, current: &Path, rel: &str, has_children: bool) -> String {
        let folder_label = if rel == "." {
            "vault root".to_string()
        } else {
            current.file_name().map_or_else(
                || rel.to_string(),
                |name| name.to_string_lossy().into_owned(),
            )
        };

        let mut parts = vec![if has_children {
            format!(
                "Keep directly in {folder_label} (only if none of the listed subfolders fit this note)"
            )
        } else {
            format!("Keep directly in {folder_label}")
        }];

        if !has_children
            && let Some(text) = self.purposes.text(rel).map(collapse_whitespace)
            && !text.is_empty()
        {
            parts.push(text);
        }

        let at_source = self.source_dir.is_some_and(|parent| parent == current);
        if !at_source {
            let titles = self.sampled_titles(current);
            if !titles.is_empty() {
                parts.push(format!("Existing notes: {}", titles.join(", ")));
            }
        }

        parts.join(". ")
    }

    /// Format a 2-level subfolder summary that always lists every direct child folder
    /// and distributes the remaining character budget across grandchildren.
    fn format_subtree_summary(&self, folder: &Path, children: &[String], budget: usize) -> String {
        if children.is_empty() {
            return String::new();
        }

        let base_len: usize = children
            .iter()
            .map(String::len)
            .sum::<usize>()
            .saturating_add(children.len().saturating_mul(2));

        let remaining = budget.saturating_sub(base_len);
        let per_child_budget = remaining.checked_div(children.len()).unwrap_or(0);

        let mut entries = Vec::with_capacity(children.len());
        for child in children {
            if per_child_budget < 8 {
                entries.push(child.clone());
                continue;
            }
            let grandchildren = self
                .eligible_child_folders(&folder.join(child))
                .unwrap_or_default();
            if grandchildren.is_empty() {
                entries.push(child.clone());
                continue;
            }
            let mut selected = Vec::new();
            let mut used = 0usize;
            for grand in &grandchildren {
                let extra = if selected.is_empty() {
                    grand.len()
                } else {
                    grand.len().saturating_add(2)
                };
                if !selected.is_empty() && used.saturating_add(extra) > per_child_budget {
                    break;
                }
                selected.push(grand.as_str());
                used = used.saturating_add(extra);
            }
            if selected.is_empty() {
                entries.push(child.clone());
            } else if selected.len() < grandchildren.len() {
                entries.push(format!("{child} ({}, ...)", selected.join(", ")));
            } else {
                entries.push(format!("{child} ({})", selected.join(", ")));
            }
        }

        entries.join(", ")
    }

    /// Direct child folder names eligible as sort destinations, sorted.
    ///
    /// Skips:
    /// - hidden folders (`.` prefix)
    /// - folders marked `exclude` or `inbox` in `folders.toml`
    /// - the note's own source folder (when sorting from above it, e.g. `Inbox/note.md` from root)
    /// - well-known asset folder names (`assets`, `attachments`, ...) unless given an explicit purpose
    /// - non-empty folders containing zero files with `text_search` capability anywhere in their
    ///   subtree (genuinely empty folders and folders with an explicit purpose are kept)
    fn eligible_child_folders(&self, folder: &Path) -> Result<Vec<String>> {
        let mut names: Vec<String> = Vec::new();
        for child_path in self.catalog.child_dirs(folder)? {
            let Some(name) = child_path
                .file_name()
                .map(|file_name| file_name.to_string_lossy().into_owned())
            else {
                continue;
            };
            if self.source_dir.is_some_and(|source| source == child_path) {
                continue;
            }
            let rel = self.vault_relative(&child_path)?;
            if self.purposes.is_excluded(&rel) || self.purposes.is_inbox(&rel) {
                continue;
            }
            let has_explicit_purpose = self.purposes.text(&rel).is_some();
            if !has_explicit_purpose && is_asset_folder_name(&name) {
                continue;
            }
            if !has_explicit_purpose
                && !self
                    .catalog
                    .has_searchable_files_or_is_empty(&child_path, Some(SEARCHABLE_SCAN_DEPTH))
                    .unwrap_or(false)
            {
                continue;
            }
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    /// Direct searchable notes inside `folder`, excluding the note being sorted.
    fn peer_notes(&self, folder: &Path) -> Vec<PathBuf> {
        let mut files = self
            .catalog
            .searchable_files(folder, Some(0))
            .unwrap_or_default();
        files.retain(|path| path.as_path() != self.note);
        files
    }

    /// Deterministic sample of direct note titles (file stems) inside `folder`.
    fn sampled_titles(&self, folder: &Path) -> Vec<String> {
        let files = self.peer_notes(folder);
        if files.is_empty() {
            return Vec::new();
        }
        let picked = if files.len() <= MAX_NOTE_TITLES {
            files
        } else {
            let mut rng = StdRng::seed_from_u64(self.seed);
            let mut sample = files.into_iter().sample(&mut rng, MAX_NOTE_TITLES);
            sample.sort();
            sample
        };
        picked.into_iter().map(|path| file_title(&path)).collect()
    }

    /// Short one-line previews for sparse leaf folders lacking both purpose and subfolders.
    fn leaf_previews(&self, folder: &Path) -> Vec<String> {
        let files = self.peer_notes(folder);
        if files.is_empty() {
            return Vec::new();
        }
        let mut rng = StdRng::seed_from_u64(self.seed);
        let mut picked = files.into_iter().sample(&mut rng, MAX_LEAF_PREVIEWS);
        picked.sort();
        picked
            .into_iter()
            .filter_map(|path| {
                let line = first_meaningful_line(&path, PREVIEW_CHARS)?;
                Some(format!("{}: {line}", file_title(&path)))
            })
            .collect()
    }
}
