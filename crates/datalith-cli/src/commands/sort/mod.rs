//! Sort: place one note, a folder's notes, or unsorted vault notes into the folder tree.

mod report;

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};

use datalith_ai::{
    AiClient, Capability, DECISION_TIMEOUT, DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN,
    DEFAULT_MAX_DEPTH, GlobalConfig, Overrides, Purposes, SortConfig, SortOutcome, SortPlan,
    SortRequest, SortSettings, apply as apply_in_vault, collect_folder_notes,
    collect_unsorted_notes, sort_walk,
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
    /// Sort notes in all folders marked as inbox.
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
    /// Override the configured maximum depth for this run.
    #[arg(long)]
    pub(crate) max_depth: Option<usize>,
    /// Override branch split depth n (0..=3, exploring at most 2^n paths) for this run.
    #[arg(long)]
    pub(crate) branch_depth: Option<usize>,
    /// Override relative margin (0.0..=0.5) below which a step branches for this run.
    #[arg(long)]
    pub(crate) branch_margin: Option<f64>,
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
        /// How many folders deep a sort may go.
        #[arg(long)]
        max_depth: Option<usize>,
        /// Branch split depth n (0..=3, exploring at most 2^n paths: 0 = off, 1 = 2, 2 = 4, 3 = 8).
        #[arg(long)]
        branch_depth: Option<usize>,
        /// Relative margin (0.0..=0.5) below which a step splits into two branches.
        #[arg(long)]
        branch_margin: Option<f64>,
    },
}

/// Shared execution context for single-note and batch sorting runs.
struct SortRunner<'a> {
    catalog: &'a VaultCatalog,
    walk_root: &'a Path,
    purposes: &'a Purposes,
    settings: &'a SortSettings,
    client: &'a AiClient,
    wants_apply: bool,
}

impl SortRunner<'_> {
    /// Sort one note (and apply the move when `--apply` is set),
    /// refreshing the catalog after each move so later notes in a batch see updated backlinks.
    fn run_single(&self, note: &Path) -> Result<NoteResult> {
        let outcome = sort_walk(
            &SortRequest {
                catalog: self.catalog,
                root: self.walk_root,
                purposes: self.purposes,
                note,
            },
            self.settings,
            self.client,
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
        &self,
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

    fn apply_plan(&self, plan: &SortPlan) -> Result<Option<usize>> {
        if !self.wants_apply {
            return Ok(None);
        }
        if plan.destination == plan.note {
            return Ok(Some(0));
        }
        let result = apply_in_vault(self.catalog, plan)?;
        self.catalog
            .refresh_paths(result.affected_paths(&plan.note, &plan.destination));
        Ok(Some(result.updated_sources))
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
        max_depth,
        branch_depth,
        branch_margin,
        apply: wants_apply,
        json,
    } = args;
    if let Some(SortCommand::Config {
        model,
        max_depth,
        branch_depth,
        branch_margin,
    }) = command
    {
        return configure(model, max_depth, branch_depth, branch_margin);
    }

    let walk_root = root.unwrap_or_else(|| PathBuf::from("."));
    let Some(vault_root) = vault::discover_vault(&walk_root) else {
        bail!(
            "{} is inside no Datalith vault (no {} folder found by walking up). \
Open the folder in Datalith once, or sort from inside an existing vault",
            walk_root.display(),
            datalith_vault::DATALITH_DIR_NAME
        );
    };
    let catalog = vault::open_catalog(&vault_root)?;

    let overrides = Overrides {
        model,
        max_depth,
        branch_depth,
        branch_margin,
    };
    let config = SortConfig::load(Some(&vault_root), &overrides)?;
    let purposes = Purposes::load(&vault_root)?;
    let client = AiClient::new(&config.model, DECISION_TIMEOUT)?;

    let runner = SortRunner {
        catalog: &catalog,
        walk_root: &walk_root,
        purposes: &purposes,
        settings: &config.settings,
        client: &client,
        wants_apply,
    };
    if unsorted {
        let notes = collect_unsorted_notes(&catalog, &purposes)?;
        let mut reporter = SortReporter::new(
            io::stdout(),
            &vault_root,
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
        let notes = collect_folder_notes(&catalog, &canonical, recursive)?;
        let mut reporter = SortReporter::new(
            io::stdout(),
            &vault_root,
            wants_apply,
            json,
            ReportMode::Batch,
        );
        return runner.run_batch(&notes, &mut reporter);
    }

    let result = runner.run_single(&canonical)?;
    let mut reporter = SortReporter::new(
        io::stdout(),
        &vault_root,
        wants_apply,
        json,
        ReportMode::Single,
    );
    reporter.record(&result)?;
    reporter.finish()
}

/// Save the sorting defaults: the given options, or all asked on a terminal.
fn configure(
    model: Option<String>,
    max_depth: Option<usize>,
    branch_depth: Option<usize>,
    branch_margin: Option<f64>,
) -> Result<ExitCode> {
    let mut config = GlobalConfig::load()?;
    let ask =
        model.is_none() && max_depth.is_none() && branch_depth.is_none() && branch_margin.is_none();
    if ask && !prompt::interactive() {
        bail!("Nothing to change: pass --model, --max-depth, --branch-depth, or --branch-margin");
    }
    if ask || model.is_some() {
        let model = ask_model_where(
            &config,
            model,
            "--model",
            config.sorting.model.as_deref(),
            |model| model.capability == Capability::Decision,
        )?;
        config.set_sorting_model(Some(&model))?;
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
    if ask || branch_depth.is_some() {
        let branch_depth = if let Some(value) = branch_depth {
            value
        } else {
            let current = config
                .sorting
                .branch_depth
                .unwrap_or(DEFAULT_BRANCH_DEPTH)
                .to_string();
            let value = prompt::text(
                None,
                "Branch depth (0..=3, explores 2^n paths)",
                "--branch-depth",
                Some(&current),
            )?;
            value
                .parse()
                .with_context(|| format!("{value} is not a whole number"))?
        };
        config.set_branch_depth(branch_depth)?;
    }
    if ask || branch_margin.is_some() {
        let branch_margin = if let Some(value) = branch_margin {
            value
        } else {
            let current = config
                .sorting
                .branch_margin
                .unwrap_or(DEFAULT_BRANCH_MARGIN)
                .to_string();
            let value = prompt::text(
                None,
                "Branch margin (0.0..=0.5)",
                "--branch-margin",
                Some(&current),
            )?;
            value
                .parse()
                .with_context(|| format!("{value} is not a number"))?
        };
        config.set_branch_margin(branch_margin)?;
    }
    config.save()?;
    println!("sorting settings saved");
    Ok(ExitCode::SUCCESS)
}
