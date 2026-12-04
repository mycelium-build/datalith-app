//! The todo slice (S5C): a todo.txt list as both apps show it (architecture §2.3, §11 decision 8).
//!
//! The list is the desktop's `datalith_core::todo_txt::TodoTxtWorkspace` in source mode: its
//! filter (`FilterKind`), sort (`SortKind`, ascending or descending), search and expansion are the
//! desktop's, and each edit rewrites only the lines it changes. Mobile adds the tag filter of a
//! tapped `+project` or `@context` pill, shown as a chip, as both apps did.
//!
//! - The bar: ← → · Filter · Sort; the "Search tasks…" field heads the list, the add field ends it.
//! - Edits apply at once to the list shown and are written in order on the serial lane, each over
//!   the text the previous one left. A failed write says so and reads the file again. A change
//!   from outside is read again once no write is on its way.
//! - The task sheet edits priority and date at once; the description stays in the shell's field,
//!   reported as typed, and is written when the sheet closes or another edit runs.
//! - Delete takes the task and its subtasks; the toast's Undo puts the text back while nothing
//!   else changed it.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use datalith_core::todo_txt::{FilterKind, FocusTarget, SortKind, TodoTxtWorkspace};

use crate::IconId;
use crate::catalog::{self, CommandId, ScreenId, SurfaceId, SurfaceView};
use crate::document::{self, Content};
use crate::files::{self, Sheet};
use crate::strings::{self, TextId};
use crate::toasts;
use crate::update::{Job, Outbox, State};
use crate::view::{FileRowKind, SheetView, ToastKind};

/// The todo list the core shows, as plain data: its text and how it is shown. The desktop's
/// workspace is built from it for each read or edit (`txtodo`'s tasks cannot cross threads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoDoc {
    pub source: String,
    pub read_only: bool,
    pub filter: FilterKind,
    pub sort: Option<SortKind>,
    pub descending: bool,
    pub query: String,
    pub expanded: BTreeSet<usize>,
    /// `+project` and `@context` tokens a task must carry (or a descendant of it), in tap order.
    pub tags: Vec<String>,
    /// Writes queued whose results have not come back: a read of the file meanwhile is stale.
    pub writes: u32,
    /// Raised by each edit: a read requested before it is stale.
    pub edits: u64,
}

impl TodoDoc {
    #[must_use]
    pub fn new(text: &str, writable: bool) -> Self {
        let workspace = TodoTxtWorkspace::from_source(text, !writable);
        let mut doc = Self {
            source: text.to_owned(),
            read_only: !writable,
            filter: FilterKind::All,
            sort: Some(SortKind::DateCreated),
            descending: false,
            query: String::new(),
            expanded: BTreeSet::new(),
            tags: Vec::new(),
            writes: 0,
            edits: 0,
        };
        doc.store(&workspace);
        doc
    }

    /// The desktop's workspace over the list, shown as it is.
    #[must_use]
    pub fn workspace(&self) -> TodoTxtWorkspace {
        let mut workspace = TodoTxtWorkspace::from_source(&self.source, self.read_only);
        workspace.set_filter(self.filter);
        workspace.set_sort(self.sort);
        workspace.set_sort_descending(self.descending);
        workspace.set_search_query(self.query.clone());
        workspace.set_expanded(self.expanded.iter().copied().collect());
        workspace
    }

    /// Takes the text and the state `workspace` left.
    pub fn store(&mut self, workspace: &TodoTxtWorkspace) {
        workspace
            .source()
            .unwrap_or_default()
            .clone_into(&mut self.source);
        self.filter = workspace.filter();
        self.sort = workspace.sort();
        self.descending = workspace.sort_descending();
        workspace.search_query().clone_into(&mut self.query);
        self.expanded = workspace.expanded().iter().copied().collect();
    }

    /// The rows the list shows, in order: (task index, expanded).
    #[must_use]
    pub fn visible(&self, workspace: &TodoTxtWorkspace) -> Vec<(usize, bool)> {
        let tasks = workspace.tasks();
        let tokens: Vec<Vec<String>> = tokens(&tasks);
        workspace.visible_tasks_where(|index| {
            self.tags
                .iter()
                .all(|tag| tokens.get(index).is_some_and(|tokens| tokens.contains(tag)))
        })
    }

    /// The filter or the tags hide tasks: Filter is marked.
    #[must_use]
    pub fn filtered(&self) -> bool {
        self.filter != FilterKind::All || !self.tags.is_empty()
    }

    /// The order is not the default one: Sort is marked.
    #[must_use]
    pub fn sorted(&self) -> bool {
        self.sort != Some(SortKind::DateCreated) || self.descending
    }
}

/// What the toast's Undo of a deleted task restores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoUndo {
    pub session: u64,
    pub path: String,
    pub before: Arc<str>,
    pub after: Arc<str>,
    pub expanded: Vec<usize>,
}

/// An edit of the task sheet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum TodoEdit {
    /// The description as typed: kept until the sheet closes or another edit runs.
    Text { text: String },
    /// A priority letter, `None` to clear it.
    Priority { priority: Option<String> },
    /// The next priority up (A is the highest; past it, none) or down: ⌥↑ ⌥↓, as on the desktop.
    PriorityStep { up: bool },
    /// A creation date, `YYYY-MM-DD`, or `None` to clear it.
    Date { date: Option<String> },
}

/// A task row (§2.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoRow {
    /// The task's index in the file's order: the row id, sent back in the row's actions.
    pub id: u32,
    pub depth: u32,
    pub done: bool,
    /// The priority letter.
    pub priority: Option<String>,
    /// The priority badge's colour, `0xRRGGBB` (the desktop's palette).
    pub tint: Option<u32>,
    pub description: String,
    pub date: Option<String>,
    /// `+project` and `@context` pills: a tap filters on one (`TodoTagTapped`).
    pub tags: Vec<String>,
    pub has_children: bool,
    pub collapsed: bool,
}

/// An active filter, shown as a chip; a tap clears it (`TodoChipCleared`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoChip {
    pub key: String,
    pub label: String,
    /// What a screen reader calls the chip's tap.
    pub clear_label: String,
}

/// The words of the list's own controls.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoLabels {
    /// The search field's placeholder and accessibility label.
    pub search: String,
    /// The add field's placeholder and accessibility label.
    pub add: String,
    /// A checkbox's accessibility label: to check it, to uncheck it.
    pub complete: String,
    pub incomplete: String,
    /// A parent's disclosure: its label, and its value collapsed or expanded.
    pub subtasks: String,
    pub collapsed: String,
    pub expanded: String,
    /// The clear button of the search field.
    pub clear_search: String,
}

/// A todo.txt list (§2.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoView {
    pub done: u32,
    pub total: u32,
    /// The progress, in words: "3 of 7 completed".
    pub progress: String,
    /// The search the core holds, for a field created again.
    pub query: String,
    pub chips: Vec<TodoChip>,
    pub rows: Vec<TodoRow>,
    /// Shown instead of rows when none shows.
    pub empty: Option<String>,
    /// The file could not be read as todo.txt.
    pub error: Option<String>,
    /// The add field shows: the vault is writable.
    pub can_add: bool,
    /// Checkboxes toggle: the vault is writable.
    pub can_toggle: bool,
    pub labels: TodoLabels,
}

/// A priority choice of the task sheet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoChoice {
    /// The letter; `None` clears the priority.
    pub priority: Option<String>,
    pub label: String,
    pub tint: Option<u32>,
    pub selected: bool,
}

/// The task sheet (§2.3). The description stays in the shell's field once it is shown: the shell
/// sets the field from `description` only when `id` changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TodoTaskView {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub description_label: String,
    /// Focus the description with the keyboard up (a new subtask).
    pub focus: bool,
    /// Fields, priority and date change: the vault is writable.
    pub editable: bool,
    pub priority_label: String,
    pub priorities: Vec<TodoChoice>,
    /// What ⌥↑ and ⌥↓ do, for the shortcut list.
    pub priority_up: String,
    pub priority_down: String,
    pub date_label: String,
    pub date: Option<String>,
    pub set_date: String,
    pub clear_date: String,
    /// Add subtask, Delete.
    pub actions: SurfaceView,
}

/// The desktop's priority badge palette (`datalith-ui` todo editor).
#[must_use]
pub const fn tint(letter: char) -> u32 {
    match letter {
        'A' => 0x00EF_4444,
        'B' => 0x00F9_7316,
        'C' => 0x00EA_B308,
        'D' => 0x0022_C55E,
        'E' => 0x003B_82F6,
        _ => 0x009C_A3AF,
    }
}

/// Each task's `+project` and `@context` tokens as written (txtodo cuts hyphenated names), or its
/// parent's when it has none of a kind, as the desktop inherits them.
fn tokens(tasks: &[&txtodo::Task]) -> Vec<Vec<String>> {
    let own = |description: &str, prefix: char| -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for token in description
            .split_whitespace()
            .filter(|token| token.starts_with(prefix) && token.len() > 1)
        {
            if !found.iter().any(|seen| seen == token) {
                found.push(token.to_owned());
            }
        }
        found
    };
    let mut out: Vec<(Vec<String>, Vec<String>)> = Vec::with_capacity(tasks.len());
    let mut ancestors: Vec<(usize, usize)> = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        while ancestors
            .last()
            .is_some_and(|(_, indent)| *indent >= task.indent_level)
        {
            ancestors.pop();
        }
        let parent = ancestors.last().and_then(|(at, _)| out.get(*at));
        let mut projects = own(&task.description, '+');
        let mut contexts = own(&task.description, '@');
        if let Some((parent_projects, parent_contexts)) = parent {
            if projects.is_empty() {
                projects.clone_from(parent_projects);
            }
            if contexts.is_empty() {
                contexts.clone_from(parent_contexts);
            }
        }
        out.push((projects, contexts));
        ancestors.push((index, task.indent_level));
    }
    out.into_iter()
        .map(|(mut projects, contexts)| {
            projects.extend(contexts);
            projects
        })
        .collect()
}

/// The depth of each task: how many tasks it is nested under.
fn depths(tasks: &[&txtodo::Task]) -> Vec<u32> {
    let mut stack: Vec<usize> = Vec::new();
    tasks
        .iter()
        .map(|task| {
            while stack
                .last()
                .is_some_and(|indent| *indent >= task.indent_level)
            {
                stack.pop();
            }
            let depth = u32::try_from(stack.len()).unwrap_or(u32::MAX);
            stack.push(task.indent_level);
            depth
        })
        .collect()
}

fn id(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

fn index(id: u32) -> usize {
    usize::try_from(id).unwrap_or(usize::MAX)
}

/// The filter's label, as its command names it.
const fn filter_command(filter: FilterKind) -> CommandId {
    match filter {
        FilterKind::All => CommandId::TodoShowAll,
        FilterKind::Incomplete => CommandId::TodoShowIncomplete,
        FilterKind::Completed => CommandId::TodoShowCompleted,
        FilterKind::PriorityA => CommandId::TodoShowPriorityA,
        FilterKind::PriorityB => CommandId::TodoShowPriorityB,
        FilterKind::PriorityC => CommandId::TodoShowPriorityC,
    }
}

const fn sort_command(sort: SortKind) -> CommandId {
    match sort {
        SortKind::Priority => CommandId::TodoSortPriority,
        SortKind::DateCreated => CommandId::TodoSortDate,
        SortKind::Description => CommandId::TodoSortDescription,
        SortKind::Project => CommandId::TodoSortProject,
        SortKind::Context => CommandId::TodoSortContext,
    }
}

/// The list shown can be written: a writable vault, and a file the system does not lock.
fn writable(state: &State) -> bool {
    files::writable(state) && shown(state).is_some_and(|doc| !doc.read_only)
}

/// The list shown, if it is read.
#[must_use]
pub fn shown(state: &State) -> Option<&TodoDoc> {
    match &document::visit(state)?.content {
        Content::Todo(doc) => Some(doc),
        _ => None,
    }
}

fn shown_mut(state: &mut State) -> Option<&mut TodoDoc> {
    match &mut state.vault.as_mut()?.visit.as_mut()?.content {
        Content::Todo(doc) => Some(doc),
        _ => None,
    }
}

/// The list's view.
#[must_use]
pub fn view(state: &State, doc: &TodoDoc) -> TodoView {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let workspace = doc.workspace();
    let tasks = workspace.tasks();
    let tokens = tokens(&tasks);
    let depths = depths(&tasks);
    let rows: Vec<TodoRow> = doc
        .visible(&workspace)
        .into_iter()
        .filter_map(|(at, expanded)| {
            let task = tasks.get(at)?;
            let has_children = !task.subtasks.is_empty();
            Some(TodoRow {
                id: id(at),
                depth: depths.get(at).copied().unwrap_or_default(),
                done: task.completed,
                priority: task.priority.map(|p| p.as_char().to_string()),
                tint: task.priority.map(|p| tint(p.as_char())),
                description: task.description.clone(),
                date: task.creation_date.map(|date| date.to_string()),
                tags: tokens.get(at).cloned().unwrap_or_default(),
                has_children,
                collapsed: has_children && !expanded,
            })
        })
        .collect();
    let total = id(workspace.task_count());
    let done = id(workspace.completed_count());
    let mut chips = Vec::new();
    if workspace.filter() != FilterKind::All {
        let label = strings::text(filter_command(workspace.filter()).spec().label, locale);
        chips.push(chip("filter", label, locale));
    }
    for tag in &doc.tags {
        chips.push(chip(&format!("tag:{tag}"), tag, locale));
    }
    let writable = writable(state);
    TodoView {
        done,
        total,
        progress: strings::format(
            TextId::TodoProgress,
            locale,
            &[("done", &done.to_string()), ("total", &total.to_string())],
        ),
        query: workspace.search_query().to_owned(),
        chips,
        empty: rows.is_empty().then(|| {
            text(if total == 0 {
                TextId::TodoEmpty
            } else {
                TextId::TodoNoMatch
            })
        }),
        rows,
        error: workspace
            .parse_errors()
            .first()
            .map(|reason| strings::format(TextId::TodoParseError, locale, &[("reason", reason)])),
        can_add: writable,
        can_toggle: writable,
        labels: TodoLabels {
            search: text(TextId::TodoSearch),
            add: text(TextId::TodoAdd),
            complete: text(TextId::TodoComplete),
            incomplete: text(TextId::TodoIncomplete),
            subtasks: text(TextId::TodoSubtasks),
            collapsed: text(TextId::TodoCollapsed),
            expanded: text(TextId::TodoExpanded),
            clear_search: text(TextId::TodoClearSearch),
        },
    }
}

fn chip(key: &str, label: &str, locale: &str) -> TodoChip {
    TodoChip {
        key: key.to_owned(),
        label: label.to_owned(),
        clear_label: strings::format(TextId::TodoClearChip, locale, &[("chip", label)]),
    }
}

/// The marked state of a choice of the Filter and Sort sheets, and of the bar's Filter and Sort.
#[must_use]
pub fn marked(state: &State, command: CommandId) -> bool {
    let Some(doc) = shown(state) else {
        return false;
    };
    match command {
        CommandId::TodoFilter => doc.filtered(),
        CommandId::TodoSort => doc.sorted(),
        CommandId::TodoSortAscending => !doc.descending,
        CommandId::TodoSortDescending => doc.descending,
        _ => filter_command(doc.filter) == command || doc.sort.map(sort_command) == Some(command),
    }
}

/// The sheet's surface, its items marked as the list is.
fn sheet_surface(state: &State, surface: SurfaceId) -> SurfaceView {
    let context = files::context(state, ScreenId::Todo);
    let locale = &state.config.locale;
    SurfaceView {
        surface,
        kind: surface.kind(),
        items: catalog::item_models(surface, &context)
            .into_iter()
            .map(|mut model| {
                model.marked = marked(state, model.command);
                if surface == SurfaceId::TodoTask {
                    model.enabled = writable(state);
                }
                model.resolve_on(surface, locale)
            })
            .collect(),
    }
}

/// The Filter, Sort and task sheets.
#[must_use]
pub fn sheet_view(state: &State, sheet: &Sheet) -> Option<SheetView> {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    match sheet {
        Sheet::TodoFilter => Some(SheetView::TodoFilter {
            title: text(TextId::CommandTodoFilter),
            actions: sheet_surface(state, SurfaceId::TodoFilter),
        }),
        Sheet::TodoSort => Some(SheetView::TodoSort {
            title: text(TextId::CommandTodoSort),
            actions: sheet_surface(state, SurfaceId::TodoSort),
        }),
        Sheet::TodoTask { id, draft, focus } => {
            let workspace = shown(state).map(TodoDoc::workspace);
            let task = workspace
                .as_ref()
                .and_then(|workspace| workspace.task(index(*id)));
            let priority = task
                .and_then(|task| task.priority)
                .map(txtodo::Priority::as_char);
            let mut letters: Vec<Option<char>> = datalith_core::todo_txt::PRIORITY_VALUES.to_vec();
            if !letters.contains(&priority) {
                letters.push(priority);
            }
            let editable = writable(state);
            Some(SheetView::TodoTask {
                task: TodoTaskView {
                    id: *id,
                    title: text(TextId::TodoTaskTitle),
                    description: draft
                        .clone()
                        .unwrap_or_else(|| task.map_or_default(|task| task.description.clone())),
                    description_label: text(TextId::TodoTaskDescription),
                    focus: *focus,
                    editable,
                    priority_label: text(TextId::TodoTaskPriority),
                    priorities: letters
                        .into_iter()
                        .map(|letter| TodoChoice {
                            priority: letter.map(String::from),
                            label: letter
                                .map_or_else(|| text(TextId::TodoTaskPriorityNone), String::from),
                            tint: letter.map(tint),
                            selected: letter == priority,
                        })
                        .collect(),
                    priority_up: text(TextId::TodoTaskPriorityUp),
                    priority_down: text(TextId::TodoTaskPriorityDown),
                    date_label: text(TextId::TodoTaskDate),
                    date: task
                        .and_then(|task| task.creation_date)
                        .map(|date| date.to_string()),
                    set_date: text(TextId::TodoTaskSetDate),
                    clear_date: text(TextId::TodoTaskClearDate),
                    actions: sheet_surface(state, SurfaceId::TodoTask),
                },
            })
        }
        _ => None,
    }
}

/// Reads the list `path` for visit `visit`.
pub fn read(state: &State, out: &mut Outbox) {
    let Some(vault) = files::ready(state) else {
        return;
    };
    let (Some(path), Some(visit)) = (&vault.current, &vault.visit) else {
        return;
    };
    if visit.kind != FileRowKind::Todo {
        return;
    }
    let edits = match &visit.content {
        Content::Todo(doc) if doc.writes > 0 => return,
        Content::Todo(doc) => doc.edits,
        _ => 0,
    };
    out.jobs.push(Job::ReadTodo {
        session: vault.session,
        visit: visit.id,
        path: path.clone(),
        edits,
    });
}

/// A read of the list reported back: shown, or read again over the list shown when nothing
/// edited it meanwhile (its filter, sort and search kept; its parents expanded again).
pub fn read_done(
    state: &mut State,
    session: u64,
    visit: u64,
    edits: u64,
    result: Result<(String, bool), String>,
) {
    let Some(shown) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
        .and_then(|vault| vault.visit.as_mut())
        .filter(|shown| shown.id == visit)
    else {
        return;
    };
    let open = match &state.sheet {
        Some(Sheet::TodoTask { id, draft, .. }) => Some((index(*id), draft.is_some())),
        _ => None,
    };
    // The task the sheet shows, found again in the text read: `None`, gone (or no sheet).
    let mut follow = None;
    match (&mut shown.content, result) {
        (Content::Todo(doc), Ok((text, _))) => {
            if doc.writes == 0 && doc.edits == edits {
                let mut workspace = doc.workspace();
                let anchor = open.and_then(|(at, _)| task_line(&doc.source, at).map(str::to_owned));
                if workspace.reload(&text).is_ok() {
                    doc.store(&workspace);
                    if let (Some((at, _)), Some(anchor)) = (open, anchor) {
                        follow = Some(find_task(&doc.source, at, &anchor));
                    }
                }
            }
        }
        // Moved, deleted or mid-sync: the list stays as it is shown.
        (Content::Todo(_), Err(_)) => {}
        (content, Ok((text, writable))) => {
            *content = Content::Todo(Box::new(TodoDoc::new(&text, writable)));
        }
        (content, Err(reason)) => *content = Content::Failed(reason),
    }
    // The sheet stays on its task, wherever the change put it. Gone, the description typed is
    // kept (added as a task of its own when the sheet closes); with nothing typed, the sheet goes.
    match (follow, open) {
        (Some(Some(at)), _) => {
            if let Some(Sheet::TodoTask { id: shown, .. }) = state.sheet.as_mut() {
                *shown = id(at);
            }
        }
        (Some(None), Some((_, true))) => {
            if let Some(Sheet::TodoTask { id: shown, .. }) = state.sheet.as_mut() {
                *shown = GONE;
            }
        }
        (Some(None), _) => state.sheet = None,
        (None, _) => {}
    }
}

/// The id of a task sheet whose task a change from outside took away.
const GONE: u32 = u32::MAX;

/// The line of the task `at` in `source`, without its indentation and line break: the task
/// lines are the non-blank ones, in order, as the workspace counts them.
fn task_line(source: &str, at: usize) -> Option<&str> {
    source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .nth(at)
        .map(str::trim)
}

/// The task whose line is `anchor` in `source`, the nearest to `at` when several are.
fn find_task(source: &str, at: usize, anchor: &str) -> Option<usize> {
    source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
        .filter(|(_, line)| line.trim() == anchor)
        .map(|(index, _)| index)
        .min_by_key(|index| index.abs_diff(at))
}

/// A write reported back. A failed one says so and reads the file again.
pub fn written(
    state: &mut State,
    session: u64,
    visit: u64,
    result: Result<(), String>,
    out: &mut Outbox,
) {
    let current = state
        .vault
        .as_ref()
        .is_some_and(|vault| vault.session == session)
        && document::visit(state).is_some_and(|shown| shown.id == visit);
    if !current {
        return;
    }
    if let Some(doc) = shown_mut(state) {
        doc.writes = doc.writes.saturating_sub(1);
    }
    if let Err(reason) = result {
        let text = strings::format(
            TextId::ToastFailed,
            &state.config.locale,
            &[("reason", &reason)],
        );
        toasts::push(
            state,
            ToastKind::Error,
            IconId::TriangleAlert,
            text,
            None,
            out,
        );
        if let Some(doc) = shown_mut(state) {
            doc.edits = doc.edits.saturating_add(1);
        }
        read(state, out);
    }
}

/// Runs `edit` on the list shown, in a writable vault, and writes the text it leaves when it
/// changed. Returns where `edit` puts the focus.
fn edit(
    state: &mut State,
    out: &mut Outbox,
    edit: impl FnOnce(&mut TodoTxtWorkspace) -> Option<FocusTarget>,
) -> Option<FocusTarget> {
    if !writable(state) {
        return None;
    }
    let vault = files::ready(state)?;
    let session = vault.session;
    let path = vault.current.clone()?;
    let visit = vault.visit.as_ref()?.id;
    let doc = shown_mut(state)?;
    let mut workspace = doc.workspace();
    let before = doc.source.clone();
    let errors = workspace.parse_error_count();
    let focus = edit(&mut workspace);
    doc.store(&workspace);
    let after = doc.source.clone();
    let failure = (workspace.parse_error_count() > errors)
        .then(|| workspace.parse_errors().last().cloned())
        .flatten();
    if after != before {
        doc.edits = doc.edits.saturating_add(1);
        doc.writes = doc.writes.saturating_add(1);
        out.jobs.push(Job::WriteTodo {
            session,
            visit,
            path,
            base: before.into(),
            text: after.into(),
        });
    }
    if let Some(reason) = failure {
        let text = strings::format(
            TextId::ToastFailed,
            &state.config.locale,
            &[("reason", &reason)],
        );
        toasts::push(
            state,
            ToastKind::Error,
            IconId::TriangleAlert,
            text,
            None,
            out,
        );
    }
    focus
}

/// Writes the task sheet's description, if it was changed.
fn commit_draft(state: &mut State, out: &mut Outbox) {
    let Some(Sheet::TodoTask { id, draft, .. }) = state.sheet.as_mut() else {
        return;
    };
    let (Some(text), at) = (draft.take(), index(*id)) else {
        return;
    };
    let added = edit(state, out, |workspace| {
        if workspace.task(at).is_some() {
            workspace.update_description(at, &text);
            return None;
        }
        // Its task is gone: the text typed is kept as a task of its own, which the sheet shows.
        let count = workspace.task_count();
        workspace.add_task(&text);
        (workspace.task_count() > count).then_some(FocusTarget::Task(count))
    });
    if let (Some(FocusTarget::Task(added)), Some(Sheet::TodoTask { id: shown, .. })) =
        (added, state.sheet.as_mut())
    {
        *shown = id_of(added);
    }
}

/// The sheet goes (swiped away, Back, Escape): the task sheet's description is written first.
pub fn sheet_closing(state: &mut State, out: &mut Outbox) {
    commit_draft(state, out);
}

/// Nothing covers the list: no sheet but `sheet`, no search, no drawer over it.
fn on_list(state: &State) -> bool {
    shown(state).is_some() && !state.search_open && !state.drawer_open
}

/// The list's own actions.
pub fn action(state: &mut State, action: &crate::view::Action, out: &mut Outbox) {
    use crate::view::Action;
    if !on_list(state) {
        return;
    }
    let no_sheet = state.sheet.is_none();
    match action {
        Action::TodoAdded { text } if no_sheet => {
            let text = text.clone();
            edit(state, out, |workspace| {
                workspace.add_task(&text);
                None
            });
        }
        Action::TodoToggled { id } if no_sheet => {
            let at = index(*id);
            edit(state, out, |workspace| {
                let _ = workspace.toggle_complete(at);
                None
            });
        }
        Action::TodoOpened { id } if no_sheet => {
            if shown(state).is_some_and(|doc| doc.workspace().task(index(*id)).is_some()) {
                state.sheet = Some(Sheet::TodoTask {
                    id: *id,
                    draft: None,
                    focus: false,
                });
            }
        }
        Action::TodoCollapsed { id } if no_sheet => {
            if let Some(doc) = shown_mut(state) {
                let mut workspace = doc.workspace();
                workspace.toggle_expanded(index(*id));
                doc.store(&workspace);
            }
        }
        Action::TodoTagTapped { tag } if no_sheet => {
            if let Some(doc) = shown_mut(state)
                && !doc.tags.contains(tag)
            {
                doc.tags.push(tag.clone());
            }
        }
        Action::TodoQueryChanged { query } => {
            if let Some(doc) = shown_mut(state) {
                query.clone_into(&mut doc.query);
            }
        }
        Action::TodoChipCleared { key } if no_sheet => {
            if let Some(doc) = shown_mut(state) {
                if key == "filter" {
                    doc.filter = FilterKind::All;
                } else if let Some(tag) = key.strip_prefix("tag:") {
                    doc.tags.retain(|each| each != tag);
                }
            }
        }
        Action::TodoTaskEdited { edit: change } => task_edited(state, change.clone(), out),
        _ => {}
    }
}

fn task_edited(state: &mut State, change: TodoEdit, out: &mut Outbox) {
    if !matches!(state.sheet, Some(Sheet::TodoTask { .. })) || !writable(state) {
        return;
    }
    if let TodoEdit::Text { text } = change {
        if let Some(Sheet::TodoTask { draft, .. }) = state.sheet.as_mut() {
            *draft = Some(text);
        }
        return;
    }
    commit_draft(state, out);
    // Read after the description is written: a task gone has become a new one.
    let Some(Sheet::TodoTask { id, .. }) = state.sheet.as_ref() else {
        return;
    };
    let at = index(*id);
    edit(state, out, |workspace| {
        if workspace.task(at).is_none() {
            return None;
        }
        match change {
            TodoEdit::Priority { priority } => {
                let token = priority.map_or_default(|letter| format!("({letter})"));
                workspace.update_priority(at, &token);
            }
            TodoEdit::PriorityStep { up } => {
                let current = workspace.task(at).and_then(|task| task.priority);
                let token = datalith_core::todo_txt::stepped_priority(current, up);
                workspace.update_priority(at, &token);
            }
            TodoEdit::Date { date } => {
                if date
                    .as_deref()
                    .is_none_or(|date| datalith_core::todo_txt::parse_date(date).is_some())
                {
                    workspace.update_date(at, date.as_deref().unwrap_or_default());
                }
            }
            TodoEdit::Text { .. } => {}
        }
        None
    });
}

/// The bar's Filter and Sort, the choices of their sheets, and the task sheet's actions. False
/// when `id` is none of them.
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) -> bool {
    match id {
        CommandId::TodoFilter | CommandId::TodoSort => {
            // Only from the bar, with nothing over the list.
            let bars = document::bars_view(state);
            let offered = bars.visible
                && state.sheet.is_none()
                && on_list(state)
                && bars
                    .bar
                    .items
                    .iter()
                    .any(|item| item.command == id && item.enabled);
            if offered {
                state.sheet = Some(if id == CommandId::TodoFilter {
                    Sheet::TodoFilter
                } else {
                    Sheet::TodoSort
                });
            }
            true
        }
        CommandId::TodoShowAll
        | CommandId::TodoShowIncomplete
        | CommandId::TodoShowCompleted
        | CommandId::TodoShowPriorityA
        | CommandId::TodoShowPriorityB
        | CommandId::TodoShowPriorityC => {
            if state.sheet == Some(Sheet::TodoFilter)
                && let Some(doc) = shown_mut(state)
                && let Some(filter) = FilterKind::ALL
                    .iter()
                    .find(|filter| filter_command(**filter) == id)
            {
                doc.filter = *filter;
            }
            true
        }
        CommandId::TodoSortPriority
        | CommandId::TodoSortDate
        | CommandId::TodoSortDescription
        | CommandId::TodoSortProject
        | CommandId::TodoSortContext
        | CommandId::TodoSortAscending
        | CommandId::TodoSortDescending => {
            if state.sheet == Some(Sheet::TodoSort)
                && let Some(doc) = shown_mut(state)
            {
                match id {
                    CommandId::TodoSortAscending => doc.descending = false,
                    CommandId::TodoSortDescending => doc.descending = true,
                    _ => {
                        if let Some(sort) =
                            SortKind::ALL.iter().find(|sort| sort_command(**sort) == id)
                        {
                            doc.sort = Some(*sort);
                        }
                    }
                }
            }
            true
        }
        CommandId::TodoAddSubtask => {
            add_subtask(state, out);
            true
        }
        CommandId::TodoDelete => {
            delete(state, out);
            true
        }
        _ => false,
    }
}

/// Add subtask: the description is written, then "New subtask" goes first under the task, and
/// the sheet shows it with the keyboard up.
fn add_subtask(state: &mut State, out: &mut Outbox) {
    commit_draft(state, out);
    let Some(Sheet::TodoTask { id, .. }) = state.sheet.as_ref() else {
        return;
    };
    let parent = index(*id);
    let focus = edit(state, out, |workspace| workspace.add_subtask(parent).focus);
    if let Some(FocusTarget::Task(child)) = focus {
        state.sheet = Some(Sheet::TodoTask {
            id: id_of(child),
            draft: None,
            focus: true,
        });
    }
}

fn id_of(at: usize) -> u32 {
    id(at)
}

/// Delete: the task and its subtasks go, the sheet closes, and a toast offers Undo.
fn delete(state: &mut State, out: &mut Outbox) {
    let Some(Sheet::TodoTask { id, .. }) = state.sheet.as_ref() else {
        return;
    };
    let at = index(*id);
    let Some((before, expanded)) = shown(state).map(|doc| {
        (
            doc.source.clone(),
            doc.expanded.iter().copied().collect::<Vec<_>>(),
        )
    }) else {
        return;
    };
    // The description being typed goes with the task.
    state.sheet = None;
    edit(state, out, |workspace| {
        workspace.delete_task(at).ok().and(None)
    });
    let Some(after) = shown(state).map(|doc| doc.source.clone()) else {
        return;
    };
    if after == before {
        return;
    }
    let (Some(session), Some(path)) = (
        files::ready(state).map(|vault| vault.session),
        files::ready(state).and_then(|vault| vault.current.clone()),
    ) else {
        return;
    };
    let undo = TodoUndo {
        session,
        path,
        before: before.into(),
        after: after.into(),
        expanded,
    };
    let text = strings::text(TextId::ToastTaskDeleted, &state.config.locale).to_owned();
    toasts::push_todo(state, text, undo, out);
}

/// The toast's Undo: the list goes back to what it was, if it still is as the delete left it.
pub fn undo(state: &mut State, undo: TodoUndo, out: &mut Outbox) {
    let current = files::ready(state).is_some_and(|vault| {
        vault.session == undo.session && vault.current.as_deref() == Some(undo.path.as_str())
    });
    let intact = current && shown(state).is_some_and(|doc| *doc.source == *undo.after);
    if !intact {
        let text = strings::text(TextId::ToastTodoChanged, &state.config.locale).to_owned();
        toasts::push(
            state,
            ToastKind::Warning,
            IconId::TriangleAlert,
            text,
            None,
            out,
        );
        return;
    }
    let before = undo.before.to_string();
    let expanded: HashSet<usize> = undo.expanded.into_iter().collect();
    edit(state, out, |workspace| {
        let _ = workspace.reload(&before);
        workspace.set_expanded(expanded);
        None
    });
}
