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

/// The id of the sorting question, matched against the model's answer.
pub const QUESTION_ID: &str = "sort";

/// Lines of the note to sort shown to the model.
const NOTE_LINES: usize = 10;

/// Lines of each sampled note shown to the model.
const SAMPLE_LINES: usize = 5;

/// Longest displayed line, in characters.
const LINE_CHARS: usize = 200;

/// The instruction every branch point carries: the model's role, how to weigh
/// the evidence, and the shape of a legal answer.
pub const INSTRUCTIONS: &str = "You are filing a note into a vault's folder tree. You are given the note \
(<note>) and the folders in play: the current folder and each of its direct \
child folders (<folder>). Each folder shows the purpose the user declared, \
when present, and samples of the notes already inside.\n\
\nChoose the single best answer from the listed options: keep the note in the \
current folder, or move it into exactly one child folder. Judge by what the \
note is about, not by its file name. A declared <purpose> says what belongs \
in a folder. The samples show what actually lives there. When they disagree, \
favor the purpose. An empty folder is a fresh folder the user made for \
something new.\n\
\nAnswer with exactly one option id. Never invent options. If no option is a \
good fit, still pick the least-bad one. The caller checks your confidence and \
will discard a weak answer rather than move the note.";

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
        "<note path=\"{}\">",
        escape_attr(&folder_display(note, vault_root))
    );
    for line in meaningful_lines(note, NOTE_LINES) {
        let _ = writeln!(&mut state, "{}", escape_text(&line));
    }
    state.push_str("</note>\n\n");

    state.push_str(&folder_section(
        current,
        vault_root,
        purposes,
        settings.sample_current,
        seed,
        Some(note),
        Some(&children),
    ));

    for child in &children {
        state.push('\n');
        state.push_str(&folder_section(
            &current.join(child),
            vault_root,
            purposes,
            settings.sample_child,
            seed,
            Some(note),
            None,
        ));
    }

    Ok(Question {
        id: QUESTION_ID.to_string(),
        instructions: INSTRUCTIONS.to_string(),
        state,
        options,
    })
}

/// One folder's element of the state text:
/// purpose, direct children, sampled notes.
/// Empty parts are omitted.
/// Only the current folder lists its children, so the model sees direct folders and nothing deeper.
fn folder_section(
    folder: &Path,
    vault_root: &Path,
    purposes: &Purposes,
    sample_count: usize,
    seed: u64,
    note: Option<&Path>,
    children: Option<&[String]>,
) -> String {
    let relative = folder_display(folder, vault_root);
    let mut section = String::new();
    let _ = writeln!(&mut section, "<folder path=\"{}\">", escape_attr(&relative));
    if let Some(purpose) = purposes.text(&relative) {
        let _ = writeln!(&mut section, "<purpose>{}</purpose>", escape_text(purpose));
    }
    if let Some(children) = children
        && !children.is_empty()
    {
        let _ = writeln!(
            &mut section,
            "<child_folders>{}</child_folders>",
            children.join(", ")
        );
    }
    for (name, lines) in sampled_notes(folder, sample_count, seed, note) {
        let _ = writeln!(&mut section, "<sample path=\"{}\">", escape_attr(&name));
        for line in lines {
            let _ = writeln!(&mut section, "{}", escape_text(&line));
        }
        section.push_str("</sample>\n");
    }
    section.push_str("</folder>\n");
    section
}

/// The folder's direct child folder names, sorted; hidden folders are skipped.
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

/// Whether the path is a note kind with text worth sampling.
fn is_text_note(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        FileKind::for_path(Path::new(name))
            .is_some_and(|kind| matches!(kind, FileKind::Markdown | FileKind::TodoTxt))
    })
}

/// The sampled notes of one folder:
/// file name plus first lines, picked deterministically from the seeded RNG.
fn sampled_notes(
    folder: &Path,
    count: usize,
    seed: u64,
    exclude: Option<&Path>,
) -> Vec<(String, Vec<String>)> {
    if count == 0 {
        return Vec::new();
    }
    let files = note_files(folder, exclude);
    if files.is_empty() {
        return Vec::new();
    }
    let mut rng = StdRng::seed_from_u64(seed);
    files
        .into_iter()
        .sample(&mut rng, count)
        .into_iter()
        .map(|path| {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            (name, meaningful_lines(&path, SAMPLE_LINES))
        })
        .collect()
}

/// First meaningful lines of a note:
/// YAML frontmatter skipped, empty lines dropped, each line capped.
/// Never model-generated, never a network call.
fn meaningful_lines(path: &Path, max_lines: usize) -> Vec<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut lines = content.lines().peekable();
    if lines.peek().is_some_and(|first| first.trim() == "---") {
        lines.next();
        let mut closed = false;
        for line in lines.by_ref() {
            if line.trim() == "---" {
                closed = true;
                break;
            }
        }
        if !closed {
            return Vec::new();
        }
    }
    lines
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.chars().take(LINE_CHARS).collect())
        .take(max_lines)
        .collect()
}

/// Escape text content so note bodies cannot forge tags.
fn escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escape an attribute value, quotes included.
fn escape_attr(text: &str) -> String {
    escape_text(text).replace('"', "&quot;")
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

    /// The sample names of one folder's element of the state text.
    fn samples_of(state: &str, folder: &str) -> Vec<String> {
        let mut in_section = false;
        let mut samples: Vec<String> = Vec::new();
        for line in state.lines() {
            if let Some(rest) = line.strip_prefix("<folder path=\"") {
                in_section = rest.strip_suffix("\">") == Some(folder);
            } else if in_section && let Some(rest) = line.strip_prefix("<sample path=\"") {
                samples.push(rest.strip_suffix("\">").unwrap_or(rest).to_string());
            }
        }
        samples
    }

    /// The content lines of the first element between `open` and `close`.
    fn element_lines(state: &str, open: &str, close: &str) -> Vec<String> {
        let Some((_, after_open)) = state.split_once(open) else {
            return Vec::new();
        };
        let Some((content, _)) = after_open.split_once(close) else {
            return Vec::new();
        };
        // The first line is the tail of the open tag, not content.
        let body = content.split_once('\n').map_or("", |(_, body)| body);
        body.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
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
                .contains("<purpose>Sharpening files for projects</purpose>")
        );
        assert!(question.state.contains("Orphan body line"));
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

    #[test]
    fn the_engine_authored_prompt_text_avoids_banned_characters() {
        let root = state_vault("banned");
        let note = root.join("Orphan.md");
        let store = Purposes::load(&root).unwrap();
        let question = assemble(&root, &root, &root, &store, &note, &sampled_settings()).unwrap();

        assert!(!question.instructions.contains('—'));
        assert!(!question.instructions.contains(';'));
        for option in &question.options {
            assert!(!option.description.contains('—'), "{}", option.description);
            assert!(!option.description.contains(';'), "{}", option.description);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn note_content_is_escaped_so_it_cannot_forge_tags() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-state-escape-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Orphan.md"), "plain <tag> & more\n").unwrap();

        let question = assemble(
            &root,
            &root,
            &root,
            &Purposes::default(),
            &root.join("Orphan.md"),
            &SortSettings::default(),
        )
        .unwrap();

        assert!(question.state.contains("plain &lt;tag&gt; &amp; more"));
        assert!(!question.state.contains("plain <tag>"));
        fs::remove_dir_all(root).unwrap();
    }
}
