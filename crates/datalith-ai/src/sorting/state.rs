//! State assembly:
//! what the decision model sees at one branch point.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use datalith_core::file_types::FileKind;

use crate::common::decision::{ChoiceOption, Question};
use crate::sorting::purposes::Purposes;
use crate::sorting::walk::SortSettings;

/// Deepest folder level rendered in the tree section of the state text.
const TREE_DEPTH: usize = 2;

/// The id of the sorting question, matched against the model's answer.
pub const QUESTION_ID: &str = "sort";

/// Longest displayed summary, in characters.
const SUMMARY_CHARS: usize = 200;

/// The instruction every branch point carries.
pub const INSTRUCTIONS: &str = "The note must either stay in the current folder or move into \
exactly one of the listed child folders. Pick the single best answer.";

/// Build the question for the branch point at `current`.
///
/// The sampling inside is deterministic for a fixed (walk root, note) pair,
/// so the same sort produces the same state across runs.
///
/// # Errors
///
/// Returns an error when a folder listing fails.
pub fn assemble(
    root: &Path,
    current: &Path,
    vault_root: &Path,
    purposes: &Purposes,
    note: &Path,
    settings: &SortSettings,
) -> Result<Question> {
    let children = child_folders(current)?;
    let seed = sampling_seed(root, note);

    let mut options = Vec::with_capacity(children.len().saturating_add(1));
    options.push(ChoiceOption {
        id: "stay".to_string(),
        description: format!(
            "The note belongs in {}.",
            folder_display(current, vault_root)
        ),
    });
    for child in &children {
        options.push(ChoiceOption {
            id: format!("enter:{child}"),
            description: format!("The note belongs in the child folder {child}."),
        });
    }

    let mut state = String::new();
    let _ = writeln!(
        &mut state,
        "Vault folders under {}:",
        folder_display(root, vault_root)
    );
    state.push_str(&render_tree(root, TREE_DEPTH));
    let _ = writeln!(
        &mut state,
        "Note to sort: {}",
        folder_display(note, vault_root)
    );
    let _ = writeln!(&mut state, "Summary: {}", summarize(note));
    state.push('\n');

    state.push_str(&folder_section(
        current,
        vault_root,
        purposes,
        settings.sample_current,
        seed,
        Some(note),
        &children.join(", "),
    )?);

    for child in &children {
        state.push('\n');
        state.push_str(&folder_section(
            &current.join(child),
            vault_root,
            purposes,
            settings.sample_child,
            seed,
            Some(note),
            "",
        )?);
    }

    Ok(Question {
        id: QUESTION_ID.to_string(),
        instructions: INSTRUCTIONS.to_string(),
        state,
        options,
    })
}

/// One folder's contribution to the state text:
/// identity, purpose, children, sampled file summaries.
fn folder_section(
    folder: &Path,
    vault_root: &Path,
    purposes: &Purposes,
    sample_count: usize,
    seed: u64,
    note: Option<&Path>,
    children: &str,
) -> Result<String> {
    let relative = folder_display(folder, vault_root);
    let mut section = String::new();
    let _ = writeln!(&mut section, "Folder: {relative}");
    if let Some(purpose) = purposes.text(&relative) {
        let _ = writeln!(&mut section, "Purpose: {purpose}");
    }
    let child_folders = if children.is_empty() {
        child_folders(folder)?.join(", ")
    } else {
        children.to_string()
    };
    let _ = writeln!(&mut section, "Child folders: {child_folders}");
    let samples = sampled_summaries(folder, sample_count, seed, note);
    if samples.is_empty() {
        section.push_str("Sampled notes: none\n");
    } else {
        let _ = writeln!(&mut section, "Sampled notes:\n{}", samples.join("\n"));
    }
    Ok(section)
}

/// The folder's child folder names, sorted; hidden folders are skipped.
///
/// # Errors
///
/// Returns an error when the folder cannot be listed.
fn child_folders(folder: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for entry in fs::read_dir(folder)
        .with_context(|| format!("Failed to list {}", folder.display()))?
        .flatten()
    {
        if entry.file_type().is_ok_and(|file_type| file_type.is_dir()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') {
                names.push(name);
            }
        }
    }
    names.sort();
    Ok(names)
}

/// The tracked text notes of one folder, sorted by path.
/// The note being sorted never appears in the samples.
fn note_files(folder: &Path, exclude: Option<&Path>) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|file_type| file_type.is_file())
            && Some(path.as_path()) != exclude
            && is_text_note(&path)
        {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// Whether the path is a note kind with text worth summarizing.
fn is_text_note(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        FileKind::for_path(Path::new(name))
            .is_some_and(|kind| matches!(kind, FileKind::Markdown | FileKind::TodoTxt))
    })
}

/// Sampled note summaries of one folder, picked deterministically from the seeded RNG.
fn sampled_summaries(
    folder: &Path,
    count: usize,
    seed: u64,
    exclude: Option<&Path>,
) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let files = note_files(folder, exclude);
    if files.is_empty() {
        return Vec::new();
    }
    let mut rng = StdRng::seed_from_u64(seed);
    let picked: Vec<PathBuf> = files.into_iter().sample(&mut rng, count);
    picked
        .iter()
        .map(|path| {
            format!(
                "- {}: {}",
                path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned()
                ),
                summarize(path)
            )
        })
        .collect()
}

/// A one-line local summary of the note:
/// the first meaningful line, with YAML frontmatter skipped.
/// Never model-generated, never a network call.
fn summarize(path: &Path) -> String {
    let Ok(content) = fs::read_to_string(path) else {
        return String::new();
    };
    let mut lines = content.lines();
    if lines.next().is_some_and(|first| first.trim() == "---") {
        loop {
            match lines.next() {
                Some(line) => {
                    if line.trim() == "---" {
                        break;
                    }
                }
                None => return String::new(),
            }
        }
    }
    let summary = lines
        .find_map(|line: &str| {
            let trimmed = line.trim();
            (!trimmed.is_empty()).then_some(trimmed)
        })
        .unwrap_or("");
    summary.chars().take(SUMMARY_CHARS).collect()
}

/// The names-only subtree of folders under `root`, indented per level.
fn render_tree(root: &Path, max_depth: usize) -> String {
    let mut out = String::new();
    render_tree_level(root, 0, max_depth, &mut out);
    out
}

fn render_tree_level(folder: &Path, depth: usize, max_depth: usize, out: &mut String) {
    if depth >= max_depth {
        return;
    }
    for child in child_folders(folder).unwrap_or_default() {
        out.push_str(&"  ".repeat(depth));
        out.push_str("- ");
        out.push_str(&child);
        out.push('\n');
        render_tree_level(
            &folder.join(&child),
            depth.saturating_add(1),
            max_depth,
            out,
        );
    }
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

/// A display path relative to the vault root; the vault root itself shows as `.`.
pub(crate) fn folder_display(path: &Path, vault_root: &Path) -> String {
    let shown = path
        .strip_prefix(vault_root)
        .map_or_else(|_| path, |relative| relative);
    let text = shown.display().to_string();
    if text.is_empty() {
        ".".to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sorting::purposes::{PurposeEntry, Purposes};
    use crate::sorting::walk::SortSettings;
    use std::fs;
    use std::path::PathBuf;

    /// A vault with a frontmatter note at the root, three siblings to sample,
    /// two child folders with four notes each, and a hidden folder.
    fn state_vault(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-state-{name}-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Orphan.md"),
            "---\ntitle: orphan\n---\n\nOrphan body line\n",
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
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git").join("HEAD"), "ref: refs").unwrap();
        root.canonicalize().unwrap()
    }

    /// Purposes loaded from a store file naming the projects folder.
    fn purposes(vault_root: &Path) -> Purposes {
        let store = vault_root.join(".datalith");
        fs::create_dir_all(&store).unwrap();
        let entry = PurposeEntry {
            path: "projects".to_string(),
            text: "Sharpening files for projects".to_string(),
        };
        let rendered = toml::to_string(&entry).unwrap();
        fs::write(
            store.join("folders.toml"),
            format!("[[purpose]]\n{rendered}"),
        )
        .unwrap();
        Purposes::load(vault_root).unwrap()
    }

    fn sampled_settings() -> SortSettings {
        SortSettings {
            sample_current: 2,
            sample_child: 1,
            ..SortSettings::default()
        }
    }

    /// The sample lines of one folder's section of the state text.
    fn samples_of(state: &str, folder: &str) -> Vec<String> {
        let mut in_section = false;
        let mut samples: Vec<String> = Vec::new();
        for line in state.lines() {
            if let Some(name) = line.strip_prefix("Folder: ") {
                in_section = name == folder;
            } else if in_section && let Some(sample) = line.strip_prefix("- ") {
                samples.push(sample.to_string());
            }
        }
        samples
    }

    #[test]
    fn the_state_is_deterministic_for_the_same_walk() {
        let root = state_vault("deterministic");
        let note = root.join("Orphan.md");
        let settings = sampled_settings();
        let store = purposes(&root);

        let first = assemble(&root, &root, &root, &store, &note, &settings).unwrap();
        let second = assemble(&root, &root, &root, &store, &note, &settings).unwrap();

        assert_eq!(first.state, second.state);
        assert_eq!(first.options, second.options);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sampling_respects_the_budget_and_excludes_the_sorted_note() {
        let root = state_vault("budget");
        let note = root.join("Orphan.md");
        let store = Purposes::load(&root).unwrap();
        let question = assemble(&root, &root, &root, &store, &note, &sampled_settings()).unwrap();

        let current = samples_of(&question.state, ".");
        assert_eq!(current.len(), 2);
        assert!(
            current.iter().all(|sample| !sample.contains("Orphan")),
            "the sorted note must not appear in the samples: {current:?}"
        );
        assert_eq!(samples_of(&question.state, "projects").len(), 1);
        assert_eq!(samples_of(&question.state, "journal").len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_purposes_and_frontmatter_skips_reach_the_state() {
        let root = state_vault("purposes");
        let note = root.join("Orphan.md");
        let store = purposes(&root);
        let question = assemble(&root, &root, &root, &store, &note, &sampled_settings()).unwrap();

        assert!(
            question
                .state
                .contains("Purpose: Sharpening files for projects")
        );
        assert!(question.state.contains("Summary: Orphan body line"));
        assert!(!question.state.contains("title: orphan"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_options_stay_first_then_sorted_children_without_hidden_folders() {
        let root = state_vault("options");
        let note = root.join("Orphan.md");
        let store = Purposes::load(&root).unwrap();
        let question = assemble(&root, &root, &root, &store, &note, &sampled_settings()).unwrap();

        let ids: Vec<&str> = question
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(ids, ["stay", "enter:journal", "enter:projects"]);
        assert!(!question.state.contains(".git"));
        fs::remove_dir_all(root).unwrap();
    }
}
