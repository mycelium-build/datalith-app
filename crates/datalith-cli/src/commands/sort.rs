//! Sort: place one note into the vault's folder tree with a decision model.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use clap::Args;

use datalith_ai::client::RemoteModel;
use datalith_ai::config::{AiConfig, Overrides};
use datalith_ai::purposes::Purposes;
use datalith_ai::walk::{
    SortOutcome, SortPlan, SortRequest, TraceOutcome, TraceStep, Undecided, UndecidedReason,
    sort_walk,
};

use crate::common::vault;

/// How long any single decision-model call may take.
const DECISION_TIMEOUT: Duration = Duration::from_secs(30);

/// The arguments of `datalith-cli sort`.
#[derive(Args)]
pub struct SortArgs {
    /// The note to sort.
    pub(crate) file: PathBuf,
    /// Where to sort from; the walk never leaves this folder.
    pub(crate) root: Option<PathBuf>,
    /// Move the note and rewrite its backlinks; without it, print the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    /// Print the plan or undecided verdict as JSON, for programs.
    #[arg(long)]
    pub(crate) json: bool,
    /// Override the configured model for this run.
    #[arg(long)]
    pub(crate) model: Option<String>,
    /// Override the configured minimum confidence for this run.
    #[arg(long)]
    pub(crate) min_confidence: Option<f64>,
}

/// Run the sort command. Dry run by default; `--apply` moves the note through
/// the vault catalog. Exit codes: `0` for a plan, `2` for an undecided walk,
/// `1` through `main` for an operational error.
///
/// # Errors
///
/// Returns an error when the note, the vault or the configuration cannot be
/// read, or a model call fails.
pub fn run(args: SortArgs) -> Result<ExitCode> {
    let SortArgs {
        file,
        root,
        apply: wants_apply,
        json,
        model,
        min_confidence,
    } = args;

    let walk_root = root.unwrap_or_else(|| PathBuf::from("."));
    let vault_root = vault::discover_vault(&walk_root);
    if vault_root.as_ref().is_none() && wants_apply {
        bail!(
            "{} is inside no Datalith vault (no {} folder found by walking up). \
Open the folder in Datalith once, or sort from inside an existing vault",
            walk_root.display(),
            datalith_vault::DATALITH_DIR_NAME
        );
    }
    let vault_base = vault_root.clone().unwrap_or_else(|| walk_root.clone());

    let overrides = Overrides {
        model,
        min_confidence,
    };
    let config = AiConfig::load(vault_root.as_deref(), &overrides)?;
    let purposes = Purposes::load(&vault_base)?;
    let model = RemoteModel::new(&config, DECISION_TIMEOUT)?;

    let note = file.canonicalize().with_context(|| {
        format!(
            "The note {} does not exist or cannot be read",
            file.display()
        )
    })?;
    let exit_code = match sort_walk(
        &SortRequest {
            root: &walk_root,
            vault_root: &vault_base,
            purposes: &purposes,
            note: &note,
        },
        &config.settings,
        &model,
    )? {
        SortOutcome::Plan(plan) => match (wants_apply, json) {
            (true, _) => {
                let result = vault::apply_through_catalog(&vault_base, &plan)?;
                if !json {
                    println!(
                        "sorted: {} ({} backlink source(s) updated)",
                        plan.destination.display(),
                        result.updated_sources
                    );
                }
                ExitCode::SUCCESS
            }
            (false, true) => {
                println!("{}", serde_json::to_string(&SortOutcome::Plan(plan))?);
                ExitCode::SUCCESS
            }
            (false, false) => {
                print_plan(&plan);
                println!("(dry run - re-run with --apply to move)");
                ExitCode::SUCCESS
            }
        },
        SortOutcome::Undecided(undecided) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&SortOutcome::Undecided(undecided))?
                );
            } else {
                print_undecided(&undecided);
            }
            ExitCode::from(2)
        }
    };
    Ok(exit_code)
}

/// The human-readable plan.
fn print_plan(plan: &SortPlan) {
    for step in &plan.trace {
        print_step(step);
    }
    println!("sort plan:");
    println!(
        "  {} -> {}",
        plan.note.display(),
        plan.destination.display()
    );
}

/// The human-readable undecided verdict.
fn print_undecided(undecided: &Undecided) {
    for step in &undecided.trace {
        print_step(step);
    }
    println!(
        "undecided: the model could not settle at {} ({})",
        undecided.stopped_at.display(),
        reason_text(undecided.reason)
    );
    println!("  note: {}", undecided.note.display());
}

fn print_step(step: &TraceStep) {
    println!(
        "{} -> {}{}",
        step.folder.display(),
        outcome_text(&step.outcome),
        distribution(step)
    );
}

fn outcome_text(outcome: &TraceOutcome) -> String {
    match outcome {
        TraceOutcome::Stay => "stay".to_string(),
        TraceOutcome::Enter(folder) => format!("enter:{folder}"),
    }
}

const fn reason_text(reason: UndecidedReason) -> &'static str {
    match reason {
        UndecidedReason::LowConfidence => "low confidence",
        UndecidedReason::Cycle => "cycle between visited folders",
        UndecidedReason::DepthExceeded => "depth cap reached",
    }
}

/// The short distribution suffix of a trace line:
/// the top options and the model's confidence, or nothing when the provider
/// sent neither.
fn distribution(step: &TraceStep) -> String {
    let Some(probabilities) = &step.probabilities else {
        return String::new();
    };
    let mut ranked: Vec<(&String, &f64)> = probabilities.iter().collect();
    ranked.sort_by(|left, right| right.1.total_cmp(left.1));
    let tops: Vec<String> = ranked
        .iter()
        .take(3)
        .map(|(id, probability)| format!("{id} {:.2}", *probability))
        .collect();
    let confidence = step.confidence.map_or_else(
        || "none".to_string(),
        |confidence| format!("{confidence:.2}"),
    );
    format!(" ({}; confidence {})", tops.join("; "), confidence)
}
