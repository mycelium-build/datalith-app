//! State assembly:
//! what the decision model sees at one branch point.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use askama::Template;

use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use datalith_core::markdown::{FrontmatterValue, extract_frontmatter, parse_frontmatter};
use datalith_vault::VaultCatalog;
use datalith_vault::path::file_title;

use crate::common::decision::{ChoiceOption, Question};
use crate::common::prompt::NoteView;
use crate::sorting::purposes::Purposes;

/// The id of the sorting question, matched against the model's answer.
pub const QUESTION_ID: &str = "sort";

/// Lines of the note to sort shown to the model.
const NOTE_LINES: usize = 64;

/// Longest displayed line in the note state, in characters.
const LINE_CHARS: usize = 128;

/// Longest one-line preview for a leaf folder without purpose or subfolders.
const PREVIEW_CHARS: usize = 128;

/// Soft character budget for the 2-level subfolder summary inside one option.
const SUBTREE_CHAR_BUDGET: usize = 512;

/// Maximum direct note titles listed inside one folder option.
const MAX_NOTE_TITLES: usize = 8;

/// Maximum leaf-folder one-line previews when no purpose or subfolders exist.
const MAX_LEAF_PREVIEWS: usize = 4;

/// Well-known attachment/asset folder names skipped unless a purpose is declared.
const ASSET_FOLDER_NAMES: &[&str] = &["assets", "attachments", "images", "img", "media", "files"];

/// Maximum directory depth scanned when checking whether a non-empty folder holds searchable notes.
const SEARCHABLE_SCAN_DEPTH: usize = 8;

/// Frontmatter keys that carry topic signal for sorting.
const SIGNAL_FRONTMATTER_KEYS: &[&str] = &[
    "tags", "tag", "aliases", "alias", "type", "category", "topic", "topics", "subject", "hub",
];

/// The instruction every branch point carries:
/// concise, decision-native, with no chat-style formatting instructions.
const INSTRUCTIONS: &str = include_str!("../../templates/sorting/instructions.md");

/// The state of one branch point: only the note being filed.
#[derive(Template)]
#[template(path = "sorting/state.md")]
struct SortingState {
    note: NoteView,
}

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

fn is_asset_folder_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ASSET_FOLDER_NAMES.contains(&lower.as_str())
}

/// Read a note's title, selected frontmatter metadata, and first `max_lines` body lines.
fn read_note_view(path: &Path, max_lines: usize) -> NoteView {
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
fn first_meaningful_line(path: &Path, max_chars: usize) -> Option<String> {
    let view = read_note_view(path, 1);
    view.lines
        .into_iter()
        .next()
        .map(|line| line.chars().take(max_chars).collect())
}

/// Extract topic-relevant frontmatter properties (tags, aliases, category, hub, etc.).
fn extract_signal_metadata(frontmatter_content: &str) -> Vec<(String, String)> {
    let frontmatter = parse_frontmatter(frontmatter_content);
    let mut out = Vec::new();
    for property in frontmatter.properties {
        let key_lower = property.key.to_ascii_lowercase();
        if !SIGNAL_FRONTMATTER_KEYS.contains(&key_lower.as_str()) {
            continue;
        }
        let values: Vec<String> = property
            .values
            .into_iter()
            .filter_map(|value| match value {
                FrontmatterValue::Text(text) => {
                    let trimmed = collapse_whitespace(&text);
                    (!trimmed.is_empty()).then_some(trimmed)
                }
                FrontmatterValue::Link { label, target } => {
                    let chosen = if label.is_empty() { target } else { label };
                    let trimmed = collapse_whitespace(&chosen);
                    (!trimmed.is_empty()).then_some(trimmed)
                }
                FrontmatterValue::Boolean(_) => None,
            })
            .collect();
        if !values.is_empty() {
            out.push((property.key, values.join(", ")));
        }
    }
    out
}

/// Collapse runs of whitespace and newlines into single spaces.
fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Vault-relative path using `/` separators, or `"."` for the vault root.
fn vault_relative(path: &Path, vault_root: &Path) -> Result<String> {
    Ok(datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(path),
        datalith_vault::path::normalized_path(vault_root),
    )?
    .unwrap_or_else(|| ".".to_string()))
}

/// A stable sampling seed derived from the walk root and the note path.
fn sampling_seed(root: &Path, note: &Path) -> u64 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sorting::open_test_catalog;
    use crate::sorting::purposes::{PurposeEntry, Purposes};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::LazyLock;

    struct StateFixture {
        root: PathBuf,
        catalog: VaultCatalog,
        purposes: Purposes,
    }

    static SHARED_FIXTURE: LazyLock<StateFixture> = LazyLock::new(|| {
        let root = create_state_vault("shared");
        let purposes = write_projects_purpose(&root);
        let catalog = open_test_catalog(&root);
        StateFixture {
            root,
            catalog,
            purposes,
        }
    });

    fn assemble(
        catalog: &VaultCatalog,
        root: &Path,
        current: &Path,
        purposes: &Purposes,
        note: &Path,
    ) -> Result<Question> {
        let ctx = StateContext::new(catalog, root, purposes, note, None)?;
        let candidates = ctx.branch_candidates(current)?;
        Ok(ctx.question(&candidates))
    }

    /// A vault with a frontmatter note at the root, siblings, nested child folders, and `.git`.
    fn create_state_vault(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-state-{name}-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Orphan.md"),
            "---\nstatus: \"to sort\"\ntags: [rust, ai]\n---\n\nOrphan body line\n",
        )
        .unwrap();
        for note in ["A.md", "B.md", "C.md"] {
            fs::write(root.join(note), format!("{note} content")).unwrap();
        }
        for folder in ["projects", "journal"] {
            for index in 1..=4 {
                let first = folder.chars().next().unwrap_or('p');
                let note = format!("{}{index}.md", first.to_uppercase());
                let path = root.join(folder).join(note);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, format!("{folder} note {index}")).unwrap();
            }
        }
        fs::create_dir_all(root.join("projects").join("nested").join("deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git").join("HEAD"), "ref: refs").unwrap();
        root.canonicalize().unwrap()
    }

    /// Purposes loaded from a store file naming the projects folder.
    fn write_projects_purpose(vault_root: &Path) -> Purposes {
        let file = Purposes::file(vault_root);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let entry = PurposeEntry {
            path: "projects".to_string(),
            text: "Sharpening files for projects".to_string(),
            exclude: false,
            inbox: false,
        };
        let rendered = toml::to_string(&entry).unwrap();
        fs::write(file, format!("[[purpose]]\n{rendered}")).unwrap();
        Purposes::load(vault_root).unwrap()
    }

    #[test]
    fn the_state_is_deterministic_for_the_same_walk() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");

        let first = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &fixture.purposes,
            &note,
        )
        .unwrap();
        let second = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &fixture.purposes,
            &note,
        )
        .unwrap();

        assert_eq!(first.state, second.state);
        assert_eq!(first.options, second.options);
    }

    #[test]
    fn state_holds_only_the_note_with_signal_metadata_and_no_housekeeping() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");
        let question = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &fixture.purposes,
            &note,
        )
        .unwrap();

        assert!(question.state.contains("Note title: Orphan"));
        assert!(question.state.contains("tags: rust, ai"));
        assert!(question.state.contains("Orphan body line"));
        assert!(!question.state.contains("status:"));
        assert!(!question.state.contains("Sharpening files"));
        assert!(!question.state.contains("<folder"));
    }

    #[test]
    fn criteria_carry_purpose_two_level_subfolders_and_note_titles() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");
        let question = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &fixture.purposes,
            &note,
        )
        .unwrap();

        let projects = question
            .options
            .iter()
            .find(|option| option.id == "enter:projects")
            .unwrap();
        assert!(
            projects
                .description
                .contains("Sharpening files for projects"),
            "{}",
            projects.description
        );
        assert!(
            projects.description.contains("nested (deep)"),
            "{}",
            projects.description
        );
        assert!(
            projects.description.contains("P1"),
            "{}",
            projects.description
        );
    }

    #[test]
    fn root_note_omits_stay_when_subfolders_exist_and_hides_dotfiles() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");
        let empty = Purposes::default();
        let question = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &empty,
            &note,
        )
        .unwrap();

        let ids: Vec<&str> = question
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(ids, ["enter:journal", "enter:projects"]);
        assert!(
            question
                .options
                .iter()
                .all(|o| !o.description.contains(".git"))
        );
    }

    #[test]
    fn non_root_step_lists_sorted_children_then_stay_last() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");
        let empty = Purposes::default();
        let projects = fixture.root.join("projects");
        let question = assemble(&fixture.catalog, &fixture.root, &projects, &empty, &note).unwrap();

        let ids: Vec<&str> = question
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(ids, ["enter:nested", "stay"]);
    }

    #[test]
    fn stay_does_not_sample_sibling_notes_at_the_source_folder() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("projects").join("P1.md");
        let empty = Purposes::default();
        let projects = fixture.root.join("projects");
        let question = assemble(&fixture.catalog, &fixture.root, &projects, &empty, &note).unwrap();

        let stay = question
            .options
            .iter()
            .find(|option| option.id == "stay")
            .unwrap();
        assert!(
            !stay.description.contains("Existing notes:"),
            "{}",
            stay.description
        );
    }

    #[test]
    fn excluded_inbox_source_and_non_searchable_folders_are_skipped() {
        let root = create_state_vault("exclusions");
        fs::create_dir_all(root.join("Inbox")).unwrap();
        let note = root.join("Inbox").join("New.md");
        fs::write(&note, "Something about Rust").unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets").join("logo.png"), "png").unwrap();
        fs::create_dir_all(root.join("Scans")).unwrap();
        fs::write(root.join("Scans").join("receipt.png"), "png").unwrap();
        fs::create_dir_all(root.join("FreshEmpty")).unwrap();
        fs::create_dir_all(root.join("Private")).unwrap();
        fs::write(root.join("Private").join("Secret.md"), "secret").unwrap();

        Purposes::set_excluded(&root, "Private", true).unwrap();
        Purposes::set_inbox(&root, "Inbox", true).unwrap();
        let store = Purposes::load(&root).unwrap();
        let catalog = open_test_catalog(&root);

        let question = assemble(&catalog, &root, &root, &store, &note).unwrap();
        let ids: Vec<&str> = question
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert!(ids.contains(&"enter:FreshEmpty"), "{ids:?}");
        assert!(ids.contains(&"enter:projects"), "{ids:?}");
        assert!(!ids.contains(&"enter:Inbox"), "{ids:?}");
        assert!(!ids.contains(&"enter:Private"), "{ids:?}");
        assert!(!ids.contains(&"enter:assets"), "{ids:?}");
        assert!(!ids.contains(&"enter:Scans"), "{ids:?}");
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn large_folder_keeps_every_direct_child_including_late_alphabet_names() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-state-wide-{:032x}",
            rand::random::<u128>()
        ));
        let parent = root.join("04 - INTERETS");
        for name in [
            "Actualites",
            "Arts",
            "Economie",
            "Geographie",
            "Histoire",
            "Langue",
            "Litterature",
            "Loisir",
            "Politique",
            "Sciences",
            "Sciences Sociales",
            "Spiritualite",
            "Tech",
        ] {
            fs::create_dir_all(parent.join(name)).unwrap();
        }
        fs::create_dir_all(parent.join("Tech").join("Intelligence Artificielle")).unwrap();
        fs::write(root.join("Note.md"), "AI note").unwrap();
        let root = root.canonicalize().unwrap();
        let catalog = open_test_catalog(&root);

        let question = assemble(
            &catalog,
            &root,
            &root,
            &Purposes::default(),
            &root.join("Note.md"),
        )
        .unwrap();

        let interets = question
            .options
            .iter()
            .find(|option| option.id == "enter:04 - INTERETS")
            .unwrap();
        assert!(
            interets.description.contains("Tech"),
            "{}",
            interets.description
        );
        assert!(
            interets.description.contains("Intelligence Artificielle"),
            "{}",
            interets.description
        );
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_engine_authored_prompt_text_avoids_banned_characters() {
        let fixture = &*SHARED_FIXTURE;
        let note = fixture.root.join("Orphan.md");
        let question = assemble(
            &fixture.catalog,
            &fixture.root,
            &fixture.root,
            &fixture.purposes,
            &note,
        )
        .unwrap();

        assert!(!question.instructions.contains('—'));
        assert!(!question.instructions.contains(';'));
        for option in &question.options {
            assert!(!option.description.contains('—'), "{}", option.description);
            assert!(!option.description.contains(';'), "{}", option.description);
        }
    }
}
