//! The folder walk:
//! one model call per branch point, guarded at every step.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use serde::Serialize;

use crate::common::decision::{Choice, ChoiceOption, DecisionModel};
use crate::sorting::purposes::Purposes;
use crate::sorting::state;

/// The bounds every layer shares: the settings UI, the config merge,
/// and the walk all read these, so they cannot diverge.
pub const MIN_CONFIDENCE: f64 = 0.0;
/// The highest minimum confidence a vault or UI may ask for.
pub const MAX_CONFIDENCE: f64 = 1.0;
/// The shallowest walk cap.
pub const MIN_DEPTH: usize = 1;
/// The deepest walk cap: at most this many descents, so at most this many model calls per note.
pub const MAX_DEPTH: usize = 20;
/// The most note summaries sampled from one folder,
/// so a vault file cannot drive unbounded model context.
pub const MAX_SAMPLE: usize = 20;
/// The minimum confidence accepted.
pub const DEFAULT_MIN_CONFIDENCE: f64 = 0.3;
/// The walk cap used when no file names one.
pub const DEFAULT_MAX_DEPTH: usize = 6;
/// The current-folder sample count used when no file names one.
pub const DEFAULT_SAMPLE_CURRENT: usize = 5;
/// The child-folder sample count used when no file names one.
pub const DEFAULT_SAMPLE_CHILD: usize = 3;

/// Behavior the walk honors, separate from the provider settings.
#[derive(Clone, Debug)]
pub struct SortSettings {
    /// A step whose confidence (or top probability, when the provider returns no confidence)
    /// sits below this threshold ends the walk as undecided.
    pub min_confidence: f64,
    /// How far below the walk root the walk may descend.
    /// The root counts as level zero, so at most `max_depth` descents into child folders happen.
    pub max_depth: usize,
    /// Note summaries sampled from the current folder.
    pub sample_current: usize,
    /// Note summaries sampled from each listed child folder.
    pub sample_child: usize,
}

impl SortSettings {
    /// Build settings, rejecting values outside the shared bounds.
    /// Vault files travel with the vault, so every layer goes through here.
    ///
    /// # Errors
    ///
    /// Returns an error naming the field when a value is outside its bound.
    pub fn new(
        min_confidence: f64,
        max_depth: usize,
        sample_current: usize,
        sample_child: usize,
    ) -> Result<Self> {
        ensure!(
            min_confidence.is_finite()
                && (MIN_CONFIDENCE..=MAX_CONFIDENCE).contains(&min_confidence),
            "min_confidence must be a finite number between {MIN_CONFIDENCE} and {MAX_CONFIDENCE}, got {min_confidence}"
        );
        ensure!(
            (MIN_DEPTH..=MAX_DEPTH).contains(&max_depth),
            "max_depth must be between {MIN_DEPTH} and {MAX_DEPTH}, got {max_depth}"
        );
        ensure!(
            sample_current <= MAX_SAMPLE,
            "sample_current must be at most {MAX_SAMPLE}, got {sample_current}"
        );
        ensure!(
            sample_child <= MAX_SAMPLE,
            "sample_child must be at most {MAX_SAMPLE}, got {sample_child}"
        );
        Ok(Self {
            min_confidence,
            max_depth,
            sample_current,
            sample_child,
        })
    }
}

impl Default for SortSettings {
    fn default() -> Self {
        Self {
            min_confidence: DEFAULT_MIN_CONFIDENCE,
            max_depth: DEFAULT_MAX_DEPTH,
            sample_current: DEFAULT_SAMPLE_CURRENT,
            sample_child: DEFAULT_SAMPLE_CHILD,
        }
    }
}

/// What the model decides at one branch point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The note belongs in the current folder.
    Stay,
    /// Descend into this child folder, which was among the listed options.
    Enter { folder: String },
}

/// What one step of the walk decided.
#[derive(Clone, Debug, Serialize)]
pub struct TraceStep {
    /// The folder the step started from, relative to the vault root.
    pub folder: PathBuf,
    /// What the model chose there.
    pub outcome: TraceOutcome,
    /// Probability per option, when the provider returned them.
    pub probabilities: Option<BTreeMap<String, f64>>,
    /// The provider's confidence, when it returned one.
    pub confidence: Option<f64>,
}

/// The outcome recorded in a [`TraceStep`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceOutcome {
    /// The note stays in the step's folder.
    Stay,
    /// Name of the child folder the walk descended into.
    Enter(String),
}

/// A completed walk: where the note belongs, with the evidence.
#[derive(Clone, Debug, Serialize)]
pub struct SortPlan {
    /// The note as it exists on disk, absolute.
    pub note: PathBuf,
    /// Where the note belongs, absolute.
    pub destination: PathBuf,
    /// One entry per visited folder, in walk order.
    pub trace: Vec<TraceStep>,
}

/// Why a walk stopped without a destination.
/// Undecided is an answer: the user files the note themselves rather than accept a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UndecidedReason {
    /// The model's best answer scored below the confidence threshold.
    LowConfidence,
    /// The walk ran out of model calls before settling.
    DepthExceeded,
}

/// A walk that ended without a destination.
#[derive(Clone, Debug, Serialize)]
pub struct Undecided {
    /// The note that could not be sorted.
    pub note: PathBuf,
    /// Why the walk stopped.
    pub reason: UndecidedReason,
    /// The folder the walk stopped at, relative to the vault root.
    pub stopped_at: PathBuf,
    /// The option the model leaned toward when the walk stopped.
    pub preferred: String,
    /// The score of that option, when the provider returned one.
    pub confidence: Option<f64>,
    /// The steps taken before the stop, in walk order.
    pub trace: Vec<TraceStep>,
}

/// The result of a walk: a plan to apply, or an explicit undecided verdict.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SortOutcome {
    /// The note has a destination.
    Plan(SortPlan),
    /// The model could not settle within the guards.
    Undecided(Undecided),
}

/// Everything the walk needs beside the model: paths and folder purposes.
#[derive(Clone, Debug)]
pub struct SortRequest<'a> {
    /// Where to sort from. The walk never considers folders above it.
    pub root: &'a Path,
    /// The vault root; at or above `root`. Relative paths in the state text
    /// and the folder purposes are anchored here.
    pub vault_root: &'a Path,
    /// The folder purposes of the vault.
    pub purposes: &'a Purposes,
    /// The note to sort, inside `root`.
    pub note: &'a Path,
}

/// Walk the folder tree, one model call per branch point,
/// until the note has a destination or a guard ends the walk.
///
/// # Errors
///
/// Returns an error for operational failures:
/// the root or note is missing,
/// the note lies outside the root,
/// folders cannot be read,
/// or a model call fails.
/// Guards end the walk with [`SortOutcome::Undecided`] instead.
pub fn sort_walk(
    request: &SortRequest<'_>,
    settings: &SortSettings,
    model: &dyn DecisionModel,
) -> Result<SortOutcome> {
    // Embedders may build settings by hand,
    // the vault file is not the only untrusted source,
    // so the walk enforces the same bounds.
    SortSettings::new(
        settings.min_confidence,
        settings.max_depth,
        settings.sample_current,
        settings.sample_child,
    )
    .context("Invalid sorting settings")?;
    let root = request
        .root
        .canonicalize()
        .with_context(|| format!("Sort root {} is unavailable", request.root.display()))?;
    let note = request
        .note
        .canonicalize()
        .with_context(|| format!("Note {} is unavailable", request.note.display()))?;
    ensure!(
        note.starts_with(&root),
        "The note {} lies outside the sort root {}",
        note.display(),
        root.display()
    );
    ensure!(note.is_file(), "The note {} is not a file", note.display());

    let mut current = root.clone();
    let mut trace: Vec<TraceStep> = Vec::new();

    loop {
        let question = state::assemble(
            &root,
            &current,
            request.vault_root,
            request.purposes,
            &note,
            settings,
        )?;
        let mut choice = match question.options.as_slice() {
            [only] => Choice {
                selected: Some(only.id.clone()),
                probabilities: None,
                confidence: Some(1.0),
            },
            _ => model.choose(&question)?,
        };
        break_stay_tie(&mut choice);
        let Some(decision) = resolve(&choice, &question.options, settings)? else {
            return Ok(SortOutcome::Undecided(Undecided {
                note,
                reason: UndecidedReason::LowConfidence,
                stopped_at: display_path(&current, request.vault_root)?,
                preferred: preferred(&choice)
                    .context("Internal: an undecided answer names no option")?,
                confidence: gate_score(&choice),
                trace,
            }));
        };

        let step = TraceStep {
            folder: display_path(&current, request.vault_root)?,
            outcome: match &decision {
                Decision::Stay => TraceOutcome::Stay,
                Decision::Enter { folder } => TraceOutcome::Enter(folder.clone()),
            },
            probabilities: choice.probabilities.clone(),
            confidence: choice.confidence,
        };

        match decision {
            Decision::Stay => {
                let destination = current.join(file_name(&note)?);
                if destination != note && destination.exists() {
                    bail!(
                        "A file named {} already exists in {}",
                        file_name(&note)?.display(),
                        display_path(&current, request.vault_root)?.display()
                    );
                }
                trace.push(step);
                return Ok(SortOutcome::Plan(SortPlan {
                    note,
                    destination,
                    trace,
                }));
            }
            Decision::Enter { folder } => {
                // An enter beyond the cap is refused: the walk already sits at
                // the deepest level the user allows descents to.
                if trace.len() >= settings.max_depth {
                    return Ok(SortOutcome::Undecided(Undecided {
                        note,
                        reason: UndecidedReason::DepthExceeded,
                        stopped_at: display_path(&current, request.vault_root)?,
                        preferred: format!("enter:{folder}"),
                        confidence: gate_score(&choice),
                        trace,
                    }));
                }
                let next = current.join(&folder);
                trace.push(step);
                current = next;
            }
        }
    }
}

/// Read the model's answer into a decision,
/// or `None` when it scores below the confidence threshold.
///
/// # Errors
///
/// Returns an error when the answer names no option,
/// or an option that was never offered.
fn resolve(
    choice: &Choice,
    options: &[ChoiceOption],
    settings: &SortSettings,
) -> Result<Option<Decision>> {
    let selected =
        preferred(choice).context("The model returned neither a choice nor probabilities")?;
    let option = options
        .iter()
        .find(|candidate| candidate.id == selected)
        .with_context(|| {
            format!("The model chose {selected}, which is not one of the listed options")
        })?;

    if let Some(score) = gate_score(choice)
        && score < settings.min_confidence
    {
        return Ok(None);
    }

    Ok(Some(match option.id.as_str() {
        "stay" => Decision::Stay,
        id => Decision::Enter {
            folder: id
                .strip_prefix("enter:")
                .context("Internal: a listed option is neither stay nor an enter")?
                .to_string(),
        },
    }))
}

/// A near-tie between staying and entering resolves downward.
/// most of the times enter means more precise placement.
const STAY_TIE_MARGIN: f64 = 0.01;

fn break_stay_tie(choice: &mut Choice) {
    let Some(probabilities) = choice.probabilities.as_ref() else {
        return;
    };
    let selected = choice
        .selected
        .clone()
        .or_else(|| top_option(Some(probabilities)));
    if selected.as_deref() != Some("stay") {
        return;
    }
    let Some(stay) = probabilities.get("stay").copied() else {
        return;
    };
    let Some((id, enter)) = probabilities
        .iter()
        .filter(|(id, _)| id.starts_with("enter:"))
        .max_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(id, score)| (id.clone(), *score))
    else {
        return;
    };
    if (stay - enter).abs() < STAY_TIE_MARGIN {
        choice.selected = Some(id);
    }
}

/// The option the model leaned toward.
fn preferred(choice: &Choice) -> Option<String> {
    choice
        .selected
        .clone()
        .or_else(|| top_option(choice.probabilities.as_ref()))
}

/// The score the confidence gate compares.
fn gate_score(choice: &Choice) -> Option<f64> {
    choice.confidence.or_else(|| {
        let probabilities = choice.probabilities.as_ref()?;
        let selected = choice
            .selected
            .clone()
            .or_else(|| top_option(Some(probabilities)))?;
        probabilities.get(&selected).copied()
    })
}

/// The highest-probability option, when probabilities were returned.
fn top_option(probabilities: Option<&BTreeMap<String, f64>>) -> Option<String> {
    probabilities?
        .iter()
        .max_by(|left, right| left.1.total_cmp(right.1))
        .map(|(id, _)| id.clone())
}

/// The path relative to the vault root, as a path.
///
/// # Errors
///
/// Returns an error when the path lies outside the vault root.
fn display_path(path: &Path, vault_root: &Path) -> Result<PathBuf> {
    let relative = datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(path),
        datalith_vault::path::normalized_path(vault_root),
    )?
    .unwrap_or_else(|| ".".to_string());
    Ok(PathBuf::from(relative))
}

/// The file name of the note.
///
/// # Errors
///
/// Returns an error when the note path ends in `..`,
/// which cannot happen for an existing file but is checked anyway.
fn file_name(note: &Path) -> Result<PathBuf> {
    note.file_name()
        .map(PathBuf::from)
        .context("The note has no file name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::decision::Question;
    use crate::sorting::purposes::Purposes;
    use std::collections::VecDeque;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// A model that answers from a scripted sequence, one choice per branch
    /// point.
    struct ScriptedModel {
        choices: Mutex<VecDeque<Choice>>,
    }

    impl ScriptedModel {
        fn new(choices: Vec<Choice>) -> Self {
            Self {
                choices: Mutex::new(VecDeque::from(choices)),
            }
        }
    }

    impl DecisionModel for ScriptedModel {
        fn choose(&self, _question: &Question) -> Result<Choice> {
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

    fn choose_probability(id: &str, probability: f64) -> Choice {
        Choice {
            selected: Some(id.to_string()),
            probabilities: None,
            confidence: Some(probability),
        }
    }

    /// A vault with three folders under the root, one nested twice.
    fn test_vault(name: &str) -> PathBuf {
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

    /// All walk tests use an empty purposes store; one shared, never mutated.
    static PURPOSES: std::sync::LazyLock<Purposes> = std::sync::LazyLock::new(Purposes::default);

    fn request<'a>(root: &'a Path, note: &'a Path) -> SortRequest<'a> {
        SortRequest {
            root,
            vault_root: root,
            purposes: &PURPOSES,
            note,
        }
    }

    #[test]
    fn staying_at_the_root_plans_no_move() {
        let root = test_vault("stay-root");
        let note = root.join("Orphan.md");
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![choice("stay")]),
        )
        .unwrap();

        let SortOutcome::Plan(plan) = outcome else {
            panic!("a stay must produce a plan");
        };
        assert_eq!(plan.note, root.join("Orphan.md"));
        assert_eq!(plan.destination, root.join("Orphan.md"));
        assert_eq!(plan.trace.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_near_tie_between_stay_and_enter_resolves_downward() {
        let root = test_vault("stay-tie");
        let note = root.join("Orphan.md");
        let near_tie = Choice {
            selected: None,
            probabilities: Some(BTreeMap::from([
                ("stay".to_string(), 0.30),
                ("enter:projects".to_string(), 0.295),
            ])),
            confidence: None,
        };
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings {
                min_confidence: 0.25,
                ..SortSettings::default()
            },
            &ScriptedModel::new(vec![near_tie, choice("stay")]),
        )
        .unwrap();

        let SortOutcome::Plan(plan) = outcome else {
            panic!("a near tie must resolve downward, not end the walk");
        };
        assert_eq!(plan.destination, root.join("projects").join("Orphan.md"));
        assert_eq!(plan.trace.len(), 2);
        assert_eq!(
            plan.trace[0].outcome,
            TraceOutcome::Enter("projects".to_string())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_clear_stay_is_not_broken_by_a_distant_enter() {
        let root = test_vault("stay-clear");
        let note = root.join("Orphan.md");
        let clear_stay = Choice {
            selected: None,
            probabilities: Some(BTreeMap::from([
                ("stay".to_string(), 0.30),
                ("enter:projects".to_string(), 0.20),
            ])),
            confidence: None,
        };
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings {
                min_confidence: 0.25,
                ..SortSettings::default()
            },
            &ScriptedModel::new(vec![clear_stay]),
        )
        .unwrap();

        let SortOutcome::Plan(plan) = outcome else {
            panic!("a clear stay must produce a plan");
        };
        assert_eq!(plan.destination, root.join("Orphan.md"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entering_then_staying_places_the_note_two_levels_deep_in_the_trace() {
        let root = test_vault("enter-stay");
        let note = root.join("Orphan.md");
        // journal has no child folder: the walk stays there without asking the model again.
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![choice("enter:journal")]),
        )
        .unwrap();

        let SortOutcome::Plan(plan) = outcome else {
            panic!("the scripted walk must produce a plan");
        };
        assert_eq!(plan.destination, root.join("journal").join("Orphan.md"));
        assert_eq!(plan.trace.len(), 2);
        assert!(matches!(
            plan.trace[0].outcome,
            TraceOutcome::Enter(ref folder) if folder == "journal"
        ));
        assert!(matches!(plan.trace[1].outcome, TraceOutcome::Stay));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_confident_top_probability_answers_when_no_choice_was_selected() {
        let root = test_vault("probability-answer");
        let note = root.join("Orphan.md");
        let with_probabilities = Choice {
            selected: None,
            probabilities: Some(BTreeMap::from([
                ("enter:projects".to_string(), 0.9),
                ("stay".to_string(), 0.1),
            ])),
            confidence: None,
        };
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![with_probabilities, choice("stay")]),
        )
        .unwrap();

        let SortOutcome::Plan(plan) = outcome else {
            panic!("a 0.9 top probability must drive the walk");
        };
        assert_eq!(plan.destination, root.join("projects").join("Orphan.md"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_low_confidence_answer_is_undecided_and_keeps_the_trace() {
        let root = test_vault("low-confidence");
        let note = root.join("Orphan.md");
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings {
                min_confidence: 0.6,
                ..SortSettings::default()
            },
            &ScriptedModel::new(vec![choose_probability("stay", 0.4)]),
        )
        .unwrap();

        let SortOutcome::Undecided(undecided) = outcome else {
            panic!("a below-threshold answer must be undecided");
        };
        assert_eq!(undecided.reason, UndecidedReason::LowConfidence);
        assert_eq!(undecided.stopped_at, Path::new("."));
        assert_eq!(undecided.preferred, "stay");
        assert_eq!(undecided.confidence, Some(0.4));
        assert!(undecided.trace.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_low_top_probability_below_the_gate_is_undecided() {
        let root = test_vault("low-probability");
        let note = root.join("Orphan.md");
        let with_probabilities = Choice {
            selected: None,
            probabilities: Some(BTreeMap::from([
                ("enter:projects".to_string(), 0.5),
                ("stay".to_string(), 0.5),
            ])),
            confidence: None,
        };
        let outcome = sort_walk(
            &request(&root, &note),
            &SortSettings {
                min_confidence: 0.6,
                ..SortSettings::default()
            },
            &ScriptedModel::new(vec![with_probabilities]),
        )
        .unwrap();

        let SortOutcome::Undecided(undecided) = outcome else {
            panic!("a below-threshold top probability must be undecided");
        };
        assert_eq!(undecided.reason, UndecidedReason::LowConfidence);
        assert_eq!(undecided.preferred, "enter:projects");
        assert_eq!(undecided.confidence, Some(0.5));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entering_beyond_the_depth_cap_is_undecided() {
        let root = test_vault("depth-cap");
        let note = root.join("Orphan.md");
        let settings = SortSettings {
            max_depth: 1,
            ..SortSettings::default()
        };
        let outcome = sort_walk(
            &request(&root, &note),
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
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unlisted_choice_is_an_error() {
        let root = test_vault("unlisted-choice");
        let note = root.join("Orphan.md");
        let error = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![choice("enter:ghost")]),
        );

        assert!(error.is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_choice_without_probabilities_is_an_error() {
        let root = test_vault("empty-answer");
        let note = root.join("Orphan.md");
        let error = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![Choice::default()]),
        );

        assert!(error.is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_name_clash_at_the_destination_is_an_error() {
        let root = test_vault("name-clash");
        let note = root.join("Orphan.md");
        fs::write(root.join("projects").join("Orphan.md"), "existing").unwrap();
        let error = sort_walk(
            &request(&root, &note),
            &SortSettings::default(),
            &ScriptedModel::new(vec![choice("enter:projects"), choice("stay")]),
        );

        let message = error.unwrap_err().to_string();
        assert!(message.contains("already exists"), "{message}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_note_outside_the_root_is_an_error() {
        let root = test_vault("outside-root");
        let outside_note = root.join("..").join("Orphan-outside.md");
        fs::write(&outside_note, "outside").unwrap();
        let outside = request(&root, &outside_note);

        let error = sort_walk(
            &outside,
            &SortSettings::default(),
            &ScriptedModel::new(Vec::new()),
        );
        let message = error.unwrap_err().to_string();
        assert!(message.contains("outside the sort root"), "{message}");
        fs::remove_file(&outside_note).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
