//! Sort: place one note, a folder's notes, or unsorted vault notes into the folder tree.

mod report;

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};

use datalith_ai::{
    AiConfig, Capability, DECISION_TIMEOUT, DEFAULT_MAX_DEPTH, DEFAULT_MIN_CONFIDENCE,
    GlobalConfig, Overrides, Purposes, RemoteModel, SortOutcome, SortPlan, SortRequest,
    SortSettings, apply as apply_in_vault, collect_folder_notes, collect_unsorted_notes, sort_walk,
};
use datalith_vault::VaultCatalog;

use super::model::ask_model_where;
use crate::common::{prompt, vault};
use report::{NoteResult, ReportMode, SortReporter};

/// The arguments of `datalith sort`.
#[derive(Args)]
#[allow(clippy::struct_excessive_bools)]
#[command(args_conflicts_with_subcommands = true)]
pub struct SortArgs {
    #[command(subcommand)]
    pub(crate) command: Option<SortCommand>,
    /// The note or folder to sort, asked on a terminal when omitted (unless `--unsorted` is set).
    pub(crate) target: Option<PathBuf>,
    /// Sort loose notes at the vault root plus all folders marked as inbox.
    #[arg(long, conflicts_with = "target")]
    pub(crate) unsorted: bool,
    /// When sorting a folder, descend into subfolders instead of only its direct notes.
    #[arg(long)]
    pub(crate) recursive: bool,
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
    /// Move the note(s) and rewrite backlinks, without it, print the plan.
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

/// Shared execution context for single-note and batch sorting runs.
struct SortRunner<'a> {
    walk_root: &'a Path,
    vault_base: &'a Path,
    purposes: &'a Purposes,
    settings: &'a SortSettings,
    model: &'a RemoteModel,
    wants_apply: bool,
    catalog: Option<VaultCatalog>,
}

impl SortRunner<'_> {
    /// Sort one note (and apply the move when `--apply` is set),
    /// reusing a lazily opened vault catalog across moves in a batch.
    fn run_single(&mut self, note: &Path) -> Result<NoteResult> {
        let outcome = sort_walk(
            &SortRequest {
                root: self.walk_root,
                vault_root: self.vault_base,
                purposes: self.purposes,
                note,
            },
            self.settings,
            self.model,
        )?;
        match outcome {
            SortOutcome::Plan(plan) => {
                let applied_sources = self.apply_plan(&plan)?;
                Ok(NoteResult::Plan {
                    plan,
                    applied_sources,
                })
            }
            SortOutcome::Undecided(undecided) => Ok(NoteResult::Undecided(undecided)),
        }
    }

    /// Sort a slice of notes via [`Self::run_single`], streaming progress through `reporter`.
    fn run_batch(
        &mut self,
        notes: &[PathBuf],
        reporter: &mut SortReporter<impl io::Write>,
    ) -> Result<ExitCode> {
        for note in notes {
            let result = self
                .run_single(note)
                .unwrap_or_else(|error| NoteResult::Error {
                    note: note.clone(),
                    error: error.to_string(),
                });
            reporter.record(&result)?;
        }
        reporter.finish()
    }

    fn apply_plan(&mut self, plan: &SortPlan) -> Result<Option<usize>> {
        if !self.wants_apply {
            return Ok(None);
        }
        if plan.destination == plan.note {
            return Ok(Some(0));
        }
        let catalog = match self.catalog.as_ref() {
            Some(catalog) => catalog,
            None => self.catalog.insert(vault::open_catalog(self.vault_base)?),
        };
        Ok(Some(apply_in_vault(catalog, plan)?.updated_sources))
    }
}

/// Run the sort command. Dry run by default; `--apply` moves notes through the vault catalog.
/// Exit codes:
/// - `0` for a plan,
/// - `2` for an undecided walk (or batch with any undecided note),
/// - `1` through `main` for an operational error.
///
/// # Errors
///
/// Returns an error when the target, the vault or the configuration cannot be read,
/// or a model call fails on a single-note sort.
pub fn run(args: SortArgs) -> Result<ExitCode> {
    let SortArgs {
        command,
        target,
        unsorted,
        recursive,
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

    let mut runner = SortRunner {
        walk_root: &walk_root,
        vault_base: &vault_base,
        purposes: &purposes,
        settings: &config.settings,
        model: &model,
        wants_apply,
        catalog: None,
    };
    if unsorted {
        let notes = collect_unsorted_notes(&vault_base, &purposes)?;
        let mut reporter = SortReporter::new(
            io::stdout(),
            &vault_base,
            wants_apply,
            json,
            ReportMode::Batch,
        );
        return runner.run_batch(&notes, &mut reporter);
    }

    let path = PathBuf::from(prompt::text(
        target.map(|item| item.display().to_string()),
        "Note or folder",
        "<NOTE_OR_FOLDER>",
        None,
    )?);
    let canonical = path.canonicalize().with_context(|| {
        format!(
            "The path {} does not exist or cannot be read",
            path.display()
        )
    })?;

    if canonical.is_dir() {
        let notes = collect_folder_notes(&canonical, recursive)?;
        let mut reporter = SortReporter::new(
            io::stdout(),
            &vault_base,
            wants_apply,
            json,
            ReportMode::Batch,
        );
        return runner.run_batch(&notes, &mut reporter);
    }

    let result = runner.run_single(&canonical)?;
    let mut reporter = SortReporter::new(
        io::stdout(),
        &vault_base,
        wants_apply,
        json,
        ReportMode::Single,
    );
    reporter.record(&result)?;
    reporter.finish()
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
        let min_confidence = if let Some(value) = min_confidence {
            value
        } else {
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
        };
        config.set_min_confidence(min_confidence)?;
    }
    if ask || max_depth.is_some() {
        let max_depth = if let Some(value) = max_depth {
            value
        } else {
            let current = config
                .sorting
                .max_depth
                .unwrap_or(DEFAULT_MAX_DEPTH)
                .to_string();
            let value = prompt::text(None, "Maximum depth", "--max-depth", Some(&current))?;
            value
                .parse()
                .with_context(|| format!("{value} is not a whole number"))?
        };
        config.set_max_depth(max_depth)?;
    }
    config.save()?;
    println!("sorting settings saved");
    Ok(ExitCode::SUCCESS)
}
