use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use datalith_vault::VaultCatalog;

use crate::common::decision::{Choice, DecisionModel, Question};
use crate::sorting::open_test_catalog;
use crate::sorting::purposes::Purposes;

use super::*;

struct ScriptedModel {
    choices: Mutex<VecDeque<Choice>>,
    seen_option_orders: Mutex<Vec<Vec<String>>>,
}

impl ScriptedModel {
    fn new(choices: Vec<Choice>) -> Self {
        Self {
            choices: Mutex::new(VecDeque::from(choices)),
            seen_option_orders: Mutex::new(Vec::new()),
        }
    }

    fn call_count(&self) -> usize {
        self.seen_option_orders.lock().unwrap().len()
    }
}

impl DecisionModel for ScriptedModel {
    fn choose(&self, question: &Question) -> Result<Choice> {
        self.seen_option_orders.lock().unwrap().push(
            question
                .options
                .iter()
                .map(|option| option.id.clone())
                .collect(),
        );
        self.choices
            .lock()
            .map_err(|_| anyhow::anyhow!("the scripted choices are poisoned"))?
            .pop_front()
            .context("the script ran out of choices")
    }
}

fn choice(id: &str) -> Choice {
    Choice {
        selected: Some(id.to_string()),
        probabilities: None,
        confidence: Some(0.9),
    }
}

struct WalkFixture {
    root: PathBuf,
    catalog: VaultCatalog,
}

fn create_test_vault(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "datalith-ai-walk-{name}-{:032x}",
        rand::random::<u128>()
    ));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Orphan.md"), "Orphan summary line").unwrap();
    fs::write(root.join("Alpha.md"), "Alpha summary line").unwrap();
    fs::create_dir_all(root.join("projects").join("nested")).unwrap();
    fs::write(root.join("projects").join("One.md"), "One").unwrap();
    fs::create_dir_all(root.join("journal")).unwrap();
    fs::write(root.join("journal").join("Day.md"), "Day").unwrap();
    root.canonicalize().unwrap()
}

static SHARED_VAULT: LazyLock<WalkFixture> = LazyLock::new(|| {
    let root = create_test_vault("shared");
    let catalog = open_test_catalog(&root);
    WalkFixture { root, catalog }
});

static PURPOSES: LazyLock<Purposes> = LazyLock::new(Purposes::default);

fn request<'a>(catalog: &'a VaultCatalog, root: &'a Path, note: &'a Path) -> SortRequest<'a> {
    SortRequest {
        catalog,
        root,
        purposes: &PURPOSES,
        note,
    }
}

#[test]
fn explicit_hidden_notes_never_reach_the_sorter() {
    let root = create_test_vault("hidden");
    let note = root.join(".inbox/Note.md");
    fs::create_dir(root.join(".inbox")).unwrap();
    fs::write(&note, "private").unwrap();
    let catalog = open_test_catalog(&root);
    let model = ScriptedModel::new(Vec::new());
    let result = sort_walk(
        &request(&catalog, &root, &note),
        &SortSettings::default(),
        &model,
    );
    assert!(result.is_err());
    assert_eq!(model.call_count(), 0);
    drop(catalog);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn staying_at_a_leaf_root_plans_no_move() {
    let root = std::env::temp_dir().join(format!(
        "datalith-ai-walk-stay-root-{:032x}",
        rand::random::<u128>()
    ));
    fs::create_dir_all(&root).unwrap();
    let note = root.join("Orphan.md");
    fs::write(&note, "Orphan summary line").unwrap();
    let root = root.canonicalize().unwrap();
    let note = root.join("Orphan.md");
    let catalog = open_test_catalog(&root);

    let outcome = sort_walk(
        &request(&catalog, &root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(Vec::new()),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("a stay must produce a plan");
    };
    assert_eq!(plan.note, root.join("Orphan.md"));
    assert_eq!(plan.destination, root.join("Orphan.md"));
    assert_eq!(plan.trace.len(), 1);
    drop(catalog);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_near_tie_between_stay_and_enter_resolves_downward() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let near_tie = Choice {
        selected: None,
        probabilities: Some(BTreeMap::from([
            ("stay".to_string(), 0.30),
            ("enter:nested".to_string(), 0.295),
        ])),
        confidence: None,
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:projects"), near_tie]),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("a near tie must resolve downward, not end the walk");
    };
    assert_eq!(
        plan.destination,
        fixture
            .root
            .join("projects")
            .join("nested")
            .join("Orphan.md")
    );
    assert_eq!(plan.trace.len(), 3);
    assert_eq!(
        plan.trace[1].outcome,
        TraceOutcome::Enter("nested".to_string())
    );
}

#[test]
fn a_clear_stay_is_not_broken_by_a_distant_enter() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let clear_stay = Choice {
        selected: None,
        probabilities: Some(BTreeMap::from([
            ("stay".to_string(), 0.70),
            ("enter:nested".to_string(), 0.30),
        ])),
        confidence: None,
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:projects"), clear_stay]),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("a clear stay must produce a plan");
    };
    assert_eq!(
        plan.destination,
        fixture.root.join("projects").join("Orphan.md")
    );
}

#[test]
fn close_split_expands_branch_and_resolves_via_head_to_head_leaf_comparison() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    // Close split at root: projects (0.52) vs journal (0.48)
    let close_root = Choice {
        selected: Some("enter:projects".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:projects".to_string(), 0.52),
            ("enter:journal".to_string(), 0.48),
        ])),
        confidence: Some(0.52),
    };
    // Branch A (projects) enters nested (leaf), Branch B (journal) is already a leaf (0 calls).
    // Head-to-head compares projects/nested vs journal and picks journal!
    let h2h = Choice {
        selected: Some("journal".to_string()),
        probabilities: Some(BTreeMap::from([
            ("projects/nested".to_string(), 0.15),
            ("journal".to_string(), 0.85),
        ])),
        confidence: Some(0.85),
    };
    let model = ScriptedModel::new(vec![close_root, choice("enter:nested"), h2h]);
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &model,
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("head-to-head winner must produce a plan");
    };
    assert_eq!(
        plan.destination,
        fixture.root.join("journal").join("Orphan.md")
    );
    assert_eq!(model.call_count(), 3);
    let branch = plan
        .branch
        .expect("branch split must be recorded on the plan");
    assert_eq!(branch.split_at, Path::new("."));
    assert_eq!(branch.branches.len(), 2);
    let comparison = branch
        .comparison
        .expect("head-to-head comparison must be recorded");
    assert_eq!(comparison.selected.as_deref(), Some("journal"));
    assert_eq!(comparison.confidence, Some(0.85));
}

#[test]
fn branch_depth_zero_disables_branching() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let close_root = Choice {
        selected: Some("enter:projects".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:projects".to_string(), 0.56),
            ("enter:journal".to_string(), 0.44),
        ])),
        confidence: Some(0.56),
    };
    let model = ScriptedModel::new(vec![close_root, choice("stay")]);
    let settings = SortSettings {
        branch_depth: 0,
        ..SortSettings::default()
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &settings,
        &model,
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("a 56/44 margin above TIE_MARGIN without branching must settle on a plan");
    };
    assert_eq!(
        plan.destination,
        fixture.root.join("projects").join("Orphan.md")
    );
    assert!(plan.branch.is_none());
    assert_eq!(model.call_count(), 2);
}

#[test]
fn a_near_tie_with_enter_barely_ahead_of_stay_also_resolves_downward() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let enter_barely_ahead = Choice {
        selected: Some("enter:nested".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:nested".to_string(), 0.51),
            ("stay".to_string(), 0.49),
        ])),
        confidence: Some(0.51),
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:projects"), enter_barely_ahead]),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("an enter-over-stay near tie must resolve downward symmetrically");
    };
    assert_eq!(
        plan.destination,
        fixture
            .root
            .join("projects")
            .join("nested")
            .join("Orphan.md")
    );
}

#[test]
fn binary_coin_flip_is_rejected_as_undecided() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let coin_flip = Choice {
        selected: Some("enter:projects".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:projects".to_string(), 0.51),
            ("enter:journal".to_string(), 0.49),
        ])),
        confidence: Some(0.51),
    };
    // Branching expands projects (stays at projects) and journal (leaf), then head-to-head is also 51/49.
    let h2h_tie = Choice {
        selected: Some("projects".to_string()),
        probabilities: Some(BTreeMap::from([
            ("projects".to_string(), 0.51),
            ("journal".to_string(), 0.49),
        ])),
        confidence: Some(0.51),
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![coin_flip, choice("stay"), h2h_tie]),
    )
    .unwrap();

    let SortOutcome::Undecided(undecided) = outcome else {
        panic!("a 51/49 coin flip must be undecided");
    };
    assert_eq!(undecided.reason, UndecidedReason::LowConfidence);
    assert_eq!(undecided.candidates.len(), 2);
    let branch = undecided
        .branch
        .expect("branch split must be recorded on undecided");
    assert_eq!(branch.branches.len(), 2);
    assert!(branch.comparison.is_some());
}

#[test]
fn entering_then_staying_places_the_note_two_levels_deep_in_the_trace() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:journal")]),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("the scripted walk must produce a plan");
    };
    assert_eq!(
        plan.destination,
        fixture.root.join("journal").join("Orphan.md")
    );
    assert_eq!(plan.trace.len(), 2);
    assert!(matches!(
        plan.trace[0].outcome,
        TraceOutcome::Enter(ref folder) if folder == "journal"
    ));
    assert!(matches!(plan.trace[1].outcome, TraceOutcome::Stay));
}

#[test]
fn a_confident_top_probability_answers_when_no_choice_was_selected() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let with_probabilities = Choice {
        selected: None,
        probabilities: Some(BTreeMap::from([
            ("enter:projects".to_string(), 0.9),
            ("enter:journal".to_string(), 0.1),
        ])),
        confidence: None,
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![with_probabilities, choice("stay")]),
    )
    .unwrap();

    let SortOutcome::Plan(plan) = outcome else {
        panic!("a 0.9 top probability must drive the walk");
    };
    assert_eq!(
        plan.destination,
        fixture.root.join("projects").join("Orphan.md")
    );
}

#[test]
fn an_even_split_below_the_tie_margin_is_undecided_and_keeps_the_trace() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let with_probabilities = Choice {
        selected: None,
        probabilities: Some(BTreeMap::from([
            ("enter:projects".to_string(), 0.5),
            ("enter:journal".to_string(), 0.5),
        ])),
        confidence: None,
    };
    let h2h_low = Choice {
        selected: None,
        probabilities: Some(BTreeMap::from([
            ("projects".to_string(), 0.5),
            ("journal".to_string(), 0.5),
        ])),
        confidence: None,
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![with_probabilities, choice("stay"), h2h_low]),
    )
    .unwrap();

    let SortOutcome::Undecided(undecided) = outcome else {
        panic!("a 50/50 split must be undecided");
    };
    assert_eq!(undecided.reason, UndecidedReason::LowConfidence);
    assert_eq!(undecided.stopped_at, Path::new("."));
    assert_eq!(undecided.confidence, Some(0.5));
    assert_eq!(undecided.candidates.len(), 2);
    assert!(undecided.trace.is_empty());
}

#[test]
fn entering_beyond_the_depth_cap_is_undecided() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let settings = SortSettings {
        max_depth: 1,
        ..SortSettings::default()
    };
    let outcome = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &settings,
        &ScriptedModel::new(vec![choice("enter:projects"), choice("enter:nested")]),
    )
    .unwrap();

    let SortOutcome::Undecided(undecided) = outcome else {
        panic!("the cap must stop the descent");
    };
    assert_eq!(undecided.reason, UndecidedReason::DepthExceeded);
    assert_eq!(undecided.stopped_at, Path::new("projects"));
    assert_eq!(undecided.preferred, "enter:nested");
    assert_eq!(undecided.trace.len(), 1);
}

#[test]
fn an_unlisted_choice_is_an_error() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let error = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:ghost")]),
    );

    assert!(error.is_err());
}

#[test]
fn a_choice_without_probabilities_is_an_error() {
    let fixture = &*SHARED_VAULT;
    let note = fixture.root.join("Orphan.md");
    let error = sort_walk(
        &request(&fixture.catalog, &fixture.root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![Choice::default()]),
    );

    assert!(error.is_err());
}

#[test]
fn a_name_clash_at_the_destination_is_an_error() {
    let root = create_test_vault("name-clash");
    let note = root.join("Orphan.md");
    fs::write(root.join("projects").join("Orphan.md"), "existing").unwrap();
    let catalog = open_test_catalog(&root);
    let error = sort_walk(
        &request(&catalog, &root, &note),
        &SortSettings::default(),
        &ScriptedModel::new(vec![choice("enter:projects"), choice("stay")]),
    );

    let message = error.unwrap_err().to_string();
    assert!(message.contains("already exists"), "{message}");
    drop(catalog);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_note_outside_the_root_is_an_error() {
    let fixture = &*SHARED_VAULT;
    let outside_note = fixture.root.join("..").join("Orphan-outside.md");
    fs::write(&outside_note, "outside").unwrap();
    let outside = request(&fixture.catalog, &fixture.root, &outside_note);

    let error = sort_walk(
        &outside,
        &SortSettings::default(),
        &ScriptedModel::new(Vec::new()),
    );
    let message = error.unwrap_err().to_string();
    assert!(message.contains("outside the sort root"), "{message}");
    fs::remove_file(&outside_note).unwrap();
}

#[test]
fn wide_folder_branch_split_scales_with_branching_factor() {
    let candidates: Vec<Candidate> = (0..14)
        .map(|index| Candidate {
            id: format!("enter:f{index}"),
            folder: PathBuf::from(format!("f{index}")),
            description: format!("f{index}"),
        })
        .collect();
    // Close split well above 1/14 (~0.071): branches even though p2 < 0.15.
    let close_wide = Choice {
        selected: Some("enter:f0".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:f0".to_string(), 0.18),
            ("enter:f1".to_string(), 0.14),
            ("enter:f2".to_string(), 0.05),
        ])),
        confidence: Some(0.18),
    };
    let split = branch_split(&close_wide, &candidates, DEFAULT_BRANCH_MARGIN);
    assert_eq!(
        split.map(|(a, b)| (a.id.as_str(), b.id.as_str())),
        Some(("enter:f0", "enter:f1"))
    );

    // Clear 2x winner in a wide folder: relative margin 0.19 / 0.51 = 0.37 -> no branch.
    let clear_wide = Choice {
        selected: Some("enter:f0".to_string()),
        probabilities: Some(BTreeMap::from([
            ("enter:f0".to_string(), 0.35),
            ("enter:f1".to_string(), 0.16),
        ])),
        confidence: Some(0.35),
    };
    assert!(branch_split(&clear_wide, &candidates, DEFAULT_BRANCH_MARGIN).is_none());
}
