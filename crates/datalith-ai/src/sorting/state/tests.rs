use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::Result;
use datalith_vault::VaultCatalog;

use super::StateContext;
use crate::common::decision::Question;
use crate::sorting::open_test_catalog;
use crate::sorting::purposes::{PurposeEntry, Purposes};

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
