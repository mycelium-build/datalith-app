//! Sort: place one note into the vault's folder tree with a decision model.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use clap::{Args, Subcommand};

use datalith_ai::{
    AiConfig, Capability, DECISION_TIMEOUT, DEFAULT_MAX_DEPTH, DEFAULT_MIN_CONFIDENCE,
    GlobalConfig, Overrides, Purposes, RemoteModel, SortOutcome, SortPlan, SortRequest,
    TraceOutcome, TraceStep, Undecided, UndecidedReason, sort_walk,
};

use super::model::ask_model_where;
use crate::common::{prompt, vault};

/// The arguments of `datalith-cli sort`.
#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct SortArgs {
    #[command(subcommand)]
    pub(crate) command: Option<SortCommand>,
    /// The note to sort; asked on a terminal when omitted.
    pub(crate) note: Option<PathBuf>,
    /// Where to sort from; the walk never leaves this folder. Default: the current folder.
    #[arg(long)]
    pub(crate) root: Option<PathBuf>,
    /// The model alias to use, overriding the configured choice.
    #[arg(long)]
    pub(crate) model: Option<String>,
    /// Override the configured minimum confidence for this run.
    #[arg(long)]
    pub(crate) min_confidence: Option<f64>,
    /// Override the configured maximum depth for this run.
    #[arg(long)]
    pub(crate) max_depth: Option<usize>,
    /// Move the note and rewrite its backlinks; without it, print the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    /// Print the plan or undecided verdict as JSON, for programs.
    #[arg(long)]
    pub(crate) json: bool,
}

/// The sorting settings, instead of a note.
#[derive(Subcommand)]
pub enum SortCommand {
    /// Set the default model and behavior of sorting; asked on a terminal when no option is given.
    Config {
        /// The decision model sorting uses.
        #[arg(long)]
        model: Option<String>,
        /// Below this confidence a note stays where it is.
        #[arg(long)]
        min_confidence: Option<f64>,
        /// How many folders deep a sort may go.
        #[arg(long)]
        max_depth: Option<usize>,
    },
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
        command,
        note,
        root,
        model,
        min_confidence,
        max_depth,
        apply: wants_apply,
        json,
    } = args;
    if let Some(SortCommand::Config {
        model,
        min_confidence,
        max_depth,
    }) = command
    {
        return configure(model, min_confidence, max_depth);
    }
    let file = PathBuf::from(prompt::text(
        note.map(|note| note.display().to_string()),
        "Note",
        "<NOTE>",
        None,
    )?);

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
        max_depth,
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
    let outcome = sort_walk(
        &SortRequest {
            root: &walk_root,
            vault_root: &vault_base,
            purposes: &purposes,
            note: &note,
        },
        &config.settings,
        &model,
    )?;
    report(outcome, wants_apply, json, &vault_base)
}

/// Print the outcome, applying a plan first when asked; the exit code of the run.
fn report(
    outcome: SortOutcome,
    wants_apply: bool,
    json: bool,
    vault_base: &Path,
) -> Result<ExitCode> {
    let exit_code = match outcome {
        SortOutcome::Plan(plan) => match (wants_apply, json) {
            (true, true) => {
                let result = vault::apply_through_catalog(vault_base, &plan)?;
                let mut report = serde_json::to_value(&SortOutcome::Plan(plan))?;
                if let Some(object) = report.as_object_mut() {
                    object.insert("applied".to_string(), serde_json::Value::Bool(true));
                    object.insert(
                        "updated_sources".to_string(),
                        serde_json::Value::from(result.updated_sources),
                    );
                }
                println!("{report}");
                ExitCode::SUCCESS
            }
            (true, false) => {
                let result = vault::apply_through_catalog(vault_base, &plan)?;
                println!(
                    "sorted: {} ({} backlink source(s) updated)",
                    plan.destination.display(),
                    result.updated_sources
                );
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
        reason_text(undecided.reason, &undecided.preferred, undecided.confidence)
    );
    println!("  note: {}", undecided.note.display());
}

fn print_step(step: &TraceStep) {
    println!(
        "{} -> {}{}",
        step.folder.display(),
        outcome_text(&step.outcome),
        confidence(step.confidence)
    );
}

fn outcome_text(outcome: &TraceOutcome) -> String {
    match outcome {
        TraceOutcome::Stay => "stay".to_string(),
        TraceOutcome::Enter(folder) => format!("enter:{folder}"),
    }
}

fn confidence(confidence: Option<f64>) -> String {
    let score = confidence.map_or_else(
        || "none".to_string(),
        |confidence| format!("{confidence:.2}"),
    );
    format!(" (confidence {score})")
}

fn reason_text(reason: UndecidedReason, preferred: &str, confidence: Option<f64>) -> String {
    let score = confidence.map_or_else(
        || "none".to_string(),
        |confidence| format!("{confidence:.2}"),
    );
    match reason {
        UndecidedReason::LowConfidence => format!("low confidence: {preferred} at {score}"),
        UndecidedReason::DepthExceeded => {
            format!("depth cap reached: {preferred} (confidence {score})")
        }
    }
}

/// Save the sorting defaults: the given options, or all three asked on a terminal.
fn configure(
    model: Option<String>,
    min_confidence: Option<f64>,
    max_depth: Option<usize>,
) -> Result<ExitCode> {
    let mut config = GlobalConfig::load()?;
    let ask = model.is_none() && min_confidence.is_none() && max_depth.is_none();
    if ask && !prompt::interactive() {
        bail!("Nothing to change: pass --model, --min-confidence or --max-depth");
    }
    if ask || model.is_some() {
        let model = ask_model_where(&config, model, "--model", |model| {
            model.capability == Capability::Decision
        })?;
        config.set_sorting_model(Some(&model))?;
    }
    if ask || min_confidence.is_some() {
        let min_confidence = match min_confidence {
            Some(value) => value,
            None => {
                let current = config
                    .sorting
                    .min_confidence
                    .unwrap_or(DEFAULT_MIN_CONFIDENCE)
                    .to_string();
                let value = prompt::text(
                    None,
                    "Minimum confidence",
                    "--min-confidence",
                    Some(&current),
                )?;
                value
                    .parse()
                    .with_context(|| format!("{value} is not a number"))?
            }
        };
        config.set_min_confidence(min_confidence)?;
    }
    if ask || max_depth.is_some() {
        let max_depth = match max_depth {
            Some(value) => value,
            None => {
                let current = config
                    .sorting
                    .max_depth
                    .unwrap_or(DEFAULT_MAX_DEPTH)
                    .to_string();
                let value = prompt::text(None, "Maximum depth", "--max-depth", Some(&current))?;
                value
                    .parse()
                    .with_context(|| format!("{value} is not a whole number"))?
            }
        };
        config.set_max_depth(max_depth)?;
    }
    config.save()?;
    println!("sorting settings saved");
    Ok(ExitCode::SUCCESS)
}
