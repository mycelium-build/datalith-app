//! The Base slice (S6C): a `.base` file's views as both apps show them (architecture §2.3; §11
//! decisions 9 to 13).
//!
//! The views, their rows, cells, groups and summaries are the desktop's: the query is
//! `datalith_vault::base::load_snapshot`, cells and list markers are `datalith_vault::base::cells`
//! and the board's columns, drop and create rules are `datalith_vault::base::kanban`. What the
//! core adds is the mobile shape of it:
//!
//! - One view at a time, picked from the header's Views sheet or with ⌘⌥← ⌘⌥→; the view shown is
//!   remembered per Base, across ← → and launches.
//! - A tap on a row's name, a card or a graph node opens its file as a followed link. A long press
//!   on a row gives the file's action sheet (decision 13); on a kanban card, the columns it can move
//!   to and the file's actions.
//! - A tap on an editable cell edits it in place: a boolean toggles at once; text is checked with
//!   the desktop's rule (`edited_value`) when it is committed, and an error keeps the editor open.
//! - A kanban card is cover, name and one muted line, as a card of the Cards view (decision 11).
//!   A column emptied by a move stays, with 0, until the view is left (decision 10). New card asks
//!   for a title and creates the note in the column's folder on a folder board, else in the
//!   folder the Base's filters require, else in the Base's folder (decision 12).
//! - Edit definition edits the YAML through the same `EditorSession` as a note, without the
//!   Markdown keys; leaving it reads the Base again.
//! - The graph view is still drawn by the shells' own graph screens until S7.

use std::path::Path;
use std::sync::Arc;

use datalith_core::base::{BaseDefinition, BaseView as Definition, ViewType};
use datalith_vault::base::kanban::KanbanDrop;
use datalith_vault::base::{
    self as vault_base, CardImage, cell_content, cell_display_text, cell_editable, edited_value,
    kanban, list_marker,
};
use serde_json::Value;

use crate::IconId;
use crate::catalog::{self, CommandId, ScreenId, SurfaceId, SurfaceView};
use crate::document::{self, Content};
use crate::files::{self, Sheet};
use crate::strings::{self, TextId};
use crate::toasts;
use crate::update::{Job, Outbox, State};
use crate::vault::{DraftConflict, VaultSession};
use crate::view::{FileRowKind, GraphFindRow, SheetView, ToastKind};

// ---------------------------------------------------------------------------------------------
// What the shells receive.

listed_enum! {
/// What the Base view shows (a closed kind): each shell's `BaseBody` registry draws every variant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BaseBody {
    /// The Base is being read.
    Loading { text: String },
    /// The definition or its query failed. Edit definition is in the bar when it can be edited.
    Error { title: String, message: String },
    /// The view matches no file.
    Empty { text: String },
    /// Rows under their columns: the title column first and pinned, then the others.
    Table { grid: BaseGrid },
    /// One row per line: its marker and title, then the other columns, labelled.
    List { grid: BaseGrid, separator: String, indent: bool },
    /// Cards: cover, title and one muted line.
    Cards { grid: BaseGrid },
    /// A board: one column per group, cards as in Cards. `can_create`: New card is offered.
    Kanban { grid: BaseGrid },
    /// A graph: `App::graph()` is its session, a new one when `session` changes.
    Graph { session: u64 },
}
}

/// A column of the view.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseColumnView {
    /// The property's source (`file.name`, `status`, `formula.score`): the column id.
    pub key: String,
    pub label: String,
}

/// A summary entry ("Pages Sum: 350"): `key` is its column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseSummaryView {
    pub key: String,
    pub label: String,
    pub title: String,
    pub text: String,
}

/// A cell, in its column's order.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseCellView {
    pub text: String,
    /// A tap edits it (`BaseCellTapped`).
    pub editable: bool,
    /// What a screen reader reads: the column and the value.
    pub label: String,
}

/// A row, a card.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseRowView {
    /// Vault-relative: the row id, sent back in the row's actions.
    pub path: String,
    /// The title column's text, else the file's name: a tap opens the file (`BaseRowOpened`).
    pub title: String,
    pub cells: Vec<BaseCellView>,
    /// A list's marker ("1. ", "• "), when the view has one.
    pub marker: Option<String>,
    /// A card's cover: a vault-relative image, or a web address.
    pub cover: Option<String>,
    /// A card's muted line.
    pub line: Option<String>,
    /// A kanban card can move to another column.
    pub movable: bool,
}

/// A group of rows, or a kanban column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseGroupView {
    /// The group id: the group's value, as JSON. Sent back in `KanbanCardMoved`.
    pub key: String,
    /// `None`: the view is not grouped.
    pub heading: Option<String>,
    pub count: u32,
    /// The heading with its count, "Reading (2)".
    pub title: Option<String>,
    pub summaries: Vec<BaseSummaryView>,
    pub rows: Vec<BaseRowView>,
}

/// The rows of a table, list, cards or kanban view.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseGrid {
    pub columns: Vec<BaseColumnView>,
    /// The column that names a row (`file.name`, else `title`), if the view shows one.
    pub title_column: Option<u32>,
    pub groups: Vec<BaseGroupView>,
    /// The summaries of the whole view.
    pub footer: Vec<BaseSummaryView>,
    /// A board's column shown when the visit was left, by its key.
    pub column: Option<String>,
}

/// The cell being edited.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseCellEditor {
    pub row: String,
    pub column: String,
    /// What the field starts with; the field keeps what is typed.
    pub text: String,
    /// The field's accessibility label: its column.
    pub label: String,
    /// A number keyboard.
    pub numeric: bool,
    /// Why the last commit was refused, under the field.
    pub error: Option<String>,
}

/// The words of the Base screens' own controls.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseLabels {
    /// The heading of a list's or cards' summary block.
    pub summary: String,
    /// The table's title column header when the view shows no title column.
    pub name: String,
    /// The accessibility action of a row's long press.
    pub row_actions: String,
}

/// A Base (§2.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseView {
    /// The screen of the view shown: its kind (a table while the Base is read or broken).
    pub screen: ScreenId,
    /// The view shown, by name: the header's text.
    pub view: Option<String>,
    /// Views: the header's item.
    pub header: SurfaceView,
    pub body: BaseBody,
    pub cell: Option<BaseCellEditor>,
    pub labels: BaseLabels,
}

/// A view of the Views sheet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BaseViewChoice {
    pub name: String,
    pub icon: IconId,
    pub selected: bool,
}

/// A column of a card's Move to… rows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct KanbanChoice {
    pub key: String,
    pub label: String,
    /// The card's own column is greyed.
    pub enabled: bool,
}

// ---------------------------------------------------------------------------------------------
// What the query lane reads.

/// The projection of every front matter property, typed: the catalog keeps a boolean as 0 or 1.
const PROPERTIES: &str = "file.properties";

/// A note property's value as its front matter types it, when the catalog changed its type: a
/// boolean shows `true` or `false` and toggles, as both apps did.
fn typed_boolean(
    snapshot: &vault_base::BaseSnapshot,
    row: &vault_base::BaseRow,
    property: &datalith_core::base::DisplayProperty,
) -> Option<bool> {
    let datalith_core::filter::PropertyPath::Note(keys) = &property.path else {
        return None;
    };
    let properties = snapshot.projection_value(row, PROPERTIES)?;
    keys.iter()
        .try_fold(properties, |value, key| value.get(key))?
        .as_bool()
}

/// The front matter key the cell of the column `column` writes: `rating` for `note.rating`, the
/// desktop's rule (`frontmatter_key`).
fn write_key(column: &str) -> Option<String> {
    let property = datalith_core::base::DisplayProperty {
        source: column.to_owned(),
        path: datalith_core::filter::parse_property(column).ok()?,
    };
    vault_base::frontmatter_key(&property).map(str::to_owned)
}

/// The kind of a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Table,
    List,
    Cards,
    Kanban,
    Graph,
}

impl From<ViewType> for Layout {
    fn from(kind: ViewType) -> Self {
        match kind {
            ViewType::Table => Self::Table,
            ViewType::List => Self::List,
            ViewType::Cards => Self::Cards,
            ViewType::Kanban => Self::Kanban,
            ViewType::Graph => Self::Graph,
        }
    }
}

impl Layout {
    /// The screen of a view of this kind.
    #[must_use]
    pub const fn screen(self) -> ScreenId {
        match self {
            Self::Table => ScreenId::BaseTable,
            Self::List => ScreenId::BaseList,
            Self::Cards => ScreenId::BaseCards,
            Self::Kanban => ScreenId::BaseKanban,
            Self::Graph => ScreenId::BaseGraph,
        }
    }

    /// The desktop's icon of the view kind.
    const fn icon(self) -> IconId {
        match self {
            Self::Table => IconId::Base,
            Self::List => IconId::Menu,
            Self::Cards => IconId::Image,
            Self::Kanban => IconId::LayoutDashboard,
            Self::Graph => IconId::Graph,
        }
    }
}

/// A cell as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellData {
    pub text: String,
    pub editable: bool,
    /// The property's value: what an edit keeps the type of.
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowData {
    pub path: String,
    /// The file's name without its extension.
    pub name: String,
    pub cells: Vec<CellData>,
    pub marker: Option<String>,
    pub cover: Option<String>,
    pub movable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryData {
    pub key: String,
    pub label: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupData {
    pub heading: Option<String>,
    pub count: usize,
    /// The group's value (`Null` for an ungrouped view): its key, written as JSON.
    pub raw: Value,
    pub summaries: Vec<SummaryData>,
    pub rows: Vec<RowData>,
    /// A board: what a card dropped here does.
    pub drop: Option<KanbanDrop>,
    /// A board: where a new card of this column goes.
    pub target: Option<kanban::CardTarget>,
}

impl GroupData {
    fn key(&self) -> String {
        self.raw.to_string()
    }
}

/// A view, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseData {
    pub layout: Layout,
    pub columns: Vec<(String, String)>,
    pub title: Option<usize>,
    pub groups: Vec<GroupData>,
    pub footer: Vec<SummaryData>,
    pub separator: String,
    pub indent: bool,
    /// Where a new card goes when its column names no folder (decision 12).
    pub create_folder: String,
    /// A graph view's session.
    pub graph: Option<crate::graph::GraphHandle>,
}

/// What a graph view needs besides the vault: its words, and whether its physics gets a thread.
pub struct GraphOptions<'a> {
    pub locale: &'a str,
    pub physics: bool,
}

/// A view of the definition, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewChoice {
    pub name: String,
    pub layout: Layout,
}

/// What a query of a Base found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseQueried {
    /// The definition's text.
    pub source: String,
    /// The file itself can be written: its definition can be edited.
    pub writable: bool,
    pub views: Vec<ViewChoice>,
    /// The view shown: the one asked for, else the first.
    pub selected: Option<String>,
    /// The view's rows, or why the definition or its query failed.
    pub data: Result<Arc<BaseData>, String>,
    /// A definition the editor staged and never wrote (a failed save), as a note's draft.
    pub draft: Option<String>,
    pub draft_conflict: Option<DraftConflict>,
}

/// A write a Base asks for, on io-serial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaseWrite {
    /// Writes `key` in the note's front matter; `None` removes it.
    SetProperty {
        path: String,
        key: String,
        value: Option<Value>,
    },
    /// Creates the note `title`.md in `folder`, holding `property` in its front matter.
    CreateCard {
        folder: String,
        title: String,
        property: Option<(String, Value)>,
    },
}

/// What a Base write was for, so its result goes to the right place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteFor {
    Cell,
    Toggle,
    Move,
    Card,
}

/// Reads the Base `path` and its view `view` (else its first), on the query lane.
#[must_use]
pub fn query(
    session: &VaultSession,
    path: &str,
    view: Option<&str>,
    graph: &GraphOptions<'_>,
) -> BaseQueried {
    let failed = |reason: String| BaseQueried {
        source: String::new(),
        writable: false,
        views: Vec::new(),
        selected: None,
        data: Err(reason),
        draft: None,
        draft_conflict: None,
    };
    let (source, writable) = match session.read_todo(path) {
        Ok(read) => read,
        Err(reason) => return failed(reason),
    };
    let (draft, draft_conflict) = session.read_draft(path, &source);
    let definition = match BaseDefinition::parse(&source) {
        Ok(definition) => definition,
        Err(error) => {
            return BaseQueried {
                source,
                writable,
                views: Vec::new(),
                selected: None,
                data: Err(error.to_string()),
                draft,
                draft_conflict,
            };
        }
    };
    let views: Vec<ViewChoice> = definition
        .views
        .iter()
        .map(|view| ViewChoice {
            name: view.name.clone(),
            layout: view.view_type.into(),
        })
        .collect();
    let selected = view
        .filter(|name| views.iter().any(|view| view.name == *name))
        .or_else(|| views.first().map(|view| view.name.as_str()))
        .map(str::to_owned);
    let data = read_view(session, path, definition, selected.as_deref(), graph);
    BaseQueried {
        source,
        writable,
        views,
        selected,
        data: data.map(Arc::new),
        draft,
        draft_conflict,
    }
}

fn read_view(
    session: &VaultSession,
    path: &str,
    definition: BaseDefinition,
    selected: Option<&str>,
    graph: &GraphOptions<'_>,
) -> Result<BaseData, String> {
    let view = definition
        .views
        .iter()
        .find(|view| Some(view.name.as_str()) == selected)
        .ok_or_else(|| "This Base has no view".to_owned())?;
    let layout = Layout::from(view.view_type);
    let catalog = session.catalog();
    let _ = catalog.await_initial_sync();
    let snapshot = pollster::block_on(vault_base::load_snapshot(
        definition,
        selected,
        catalog.clone(),
        &[PROPERTIES],
    ))
    .map_err(|error| error.to_string())?;
    let view = snapshot
        .definition
        .views
        .get(snapshot.view_index)
        .ok_or_else(|| "This Base has no view".to_owned())?;
    if let Some(config) = view.as_graph() {
        let (model, built) = crate::graph::build(config, session.root(), &snapshot, graph.locale);
        let empty = model.nodes.is_empty();
        return Ok(BaseData {
            layout,
            columns: Vec::new(),
            title: None,
            groups: Vec::new(),
            footer: Vec::new(),
            separator: String::new(),
            indent: false,
            create_folder: String::new(),
            graph: (!empty).then(|| {
                crate::graph::GraphHandle(crate::graph::GraphSession::start(
                    model,
                    built,
                    graph.physics,
                ))
            }),
        });
    }
    Ok(view_data(session, path, &snapshot, view))
}

/// The view's rows, cells and summaries, as the desktop shows them.
#[expect(clippy::too_many_lines, reason = "one pass over the snapshot")]
fn view_data(
    session: &VaultSession,
    base: &str,
    snapshot: &vault_base::BaseSnapshot,
    view: &Definition,
) -> BaseData {
    let layout = Layout::from(view.view_type);
    let root = session.root();
    let image = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .or_else(|| view.as_kanban().and_then(|kanban| kanban.image.as_ref()))
        .map(|image| image.source.as_str());
    let order: Vec<_> = view
        .order
        .iter()
        .filter(|property| {
            !matches!(layout, Layout::Cards | Layout::Kanban)
                || image != Some(property.source.as_str())
        })
        .collect();
    let title = order
        .iter()
        .position(|property| property.source == "file.name")
        .or_else(|| order.iter().position(|property| property.source == "title"));
    let markers = view.as_list().map(|list| list.markers);
    let summary = |entry: &vault_base::SummaryDisplay| SummaryData {
        key: entry.source.clone(),
        label: entry.label.clone(),
        title: entry.title.clone(),
        text: entry.text.clone(),
    };
    let row_data = |index: usize, ordinal: usize| -> Option<RowData> {
        let row = snapshot.rows.get(index)?;
        let absolute = root.join(&row.path);
        let read_only = !session.writable() || datalith_vault::source::is_read_only(&absolute);
        let has_frontmatter = session.catalog().has_yaml_frontmatter(&row.path);
        let cells = order
            .iter()
            .map(|property| {
                // Cards and boards never edit a cell, as on the desktop.
                let editable = matches!(layout, Layout::Table | Layout::List)
                    && cell_editable(snapshot, row, property, read_only, has_frontmatter);
                if let Some(boolean) = typed_boolean(snapshot, row, property) {
                    return CellData {
                        text: boolean.to_string(),
                        editable,
                        value: Value::Bool(boolean),
                    };
                }
                let text = if editable {
                    cell_display_text(snapshot, row, property)
                } else {
                    cell_content(snapshot, row, property).text()
                };
                CellData {
                    text,
                    editable,
                    value: snapshot
                        .projection_value(row, &property.source)
                        .cloned()
                        .unwrap_or_default(),
                }
            })
            .collect();
        Some(RowData {
            path: vault_base::path_text(&row.path),
            name: vault_base::file_name(&row.path)
                .unwrap_or_default()
                .to_owned(),
            cells,
            marker: markers.map(|markers| list_marker(markers, ordinal)),
            cover: row.image.as_ref().map(|image| match image {
                CardImage::Local(path) => {
                    vault_base::path_text(path.strip_prefix(root).unwrap_or(path))
                }
                CardImage::External(url) => url.clone(),
            }),
            movable: layout == Layout::Kanban
                && kanban::card_draggable(view, read_only, has_frontmatter),
        })
    };
    let mut groups: Vec<GroupData> = Vec::new();
    for item in &snapshot.items {
        match item {
            vault_base::BaseItem::Header { label, count, .. } => groups.push(GroupData {
                heading: Some(label.clone()),
                count: *count,
                raw: Value::Null,
                summaries: snapshot
                    .group_summaries_for(label)
                    .iter()
                    .map(summary)
                    .collect(),
                rows: Vec::new(),
                drop: None,
                target: None,
            }),
            vault_base::BaseItem::Row { index, ordinal } => {
                if groups.is_empty() {
                    groups.push(GroupData {
                        heading: None,
                        count: snapshot.rows.len(),
                        raw: Value::Null,
                        summaries: Vec::new(),
                        rows: Vec::new(),
                        drop: None,
                        target: None,
                    });
                }
                if let (Some(group), Some(row)) = (groups.last_mut(), row_data(*index, *ordinal)) {
                    group.rows.push(row);
                }
            }
        }
    }
    if layout == Layout::Kanban {
        // The board's columns and their values: the desktop's.
        for (group, column) in groups.iter_mut().zip(kanban::build_columns(snapshot, view)) {
            // A boolean column holds the note's `true` or `false`, not the query's 1 or 0: a
            // move or a new card writes it as the notes hold it.
            let typed = view.as_kanban().and_then(|config| {
                let row = snapshot.rows.get(*column.rows.first()?)?;
                typed_boolean(snapshot, row, &config.group.property)
            });
            group.raw = typed.map_or(column.raw, Value::Bool);
            group.drop = kanban::drop_action(view, &group.raw);
            group.target = kanban::card_target(view, &group.raw);
        }
    }
    let folder = files::parent(base);
    BaseData {
        layout,
        columns: order
            .iter()
            .map(|property| {
                (
                    property.source.clone(),
                    snapshot.definition.display_label(property).into_owned(),
                )
            })
            .collect(),
        title,
        groups,
        footer: snapshot.summaries.iter().map(summary).collect(),
        separator: view
            .as_list()
            .map_or_default(|list| list.separators.clone()),
        indent: view.as_list().is_some_and(|list| list.indent_properties),
        create_folder: kanban::creation_folder(&snapshot.definition, view, &folder),
        graph: None,
    }
}

// ---------------------------------------------------------------------------------------------
// The state.

/// A cell in editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEdit {
    pub row: String,
    pub column: String,
    pub initial: String,
    pub value: Value,
    pub error: Option<String>,
    /// Its write is on its way.
    pub pending: bool,
}

/// The Base the core shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseDoc {
    pub source: String,
    pub writable: bool,
    pub views: Vec<ViewChoice>,
    pub selected: Option<String>,
    /// `None` while the view is read.
    pub data: Option<Result<Arc<BaseData>, String>>,
    pub cell: Option<CellEdit>,
    /// A board's columns as shown since the view was entered: an emptied one stays (decision 10).
    pub kept: Vec<(String, String)>,
    /// A board's column shown (`KanbanColumnShown`): New card creates there.
    pub column: Option<String>,
    /// The latest query asked: an older result is dropped.
    pub seq: u64,
    /// The definition's draft, as read: Edit definition starts from it (`editor::restore_draft`).
    pub draft: Option<String>,
    pub draft_conflict: Option<DraftConflict>,
}

impl BaseDoc {
    fn data(&self) -> Option<&BaseData> {
        self.data.as_ref()?.as_ref().ok().map(AsRef::as_ref)
    }

    fn layout(&self) -> Option<Layout> {
        let selected = self.selected.as_deref()?;
        self.views
            .iter()
            .find(|view| view.name == selected)
            .map(|view| view.layout)
    }

    fn group(&self, key: &str) -> Option<&GroupData> {
        self.data()?.groups.iter().find(|group| group.key() == key)
    }

    fn row(&self, path: &str) -> Option<(&GroupData, &RowData)> {
        self.data()?.groups.iter().find_map(|group| {
            group
                .rows
                .iter()
                .find(|row| row.path == path)
                .map(|row| (group, row))
        })
    }

    fn cell(&self, path: &str, column: &str) -> Option<&CellData> {
        let data = self.data()?;
        let at = data.columns.iter().position(|(key, _)| key == column)?;
        self.row(path)?.1.cells.get(at)
    }
}

/// The Base shown, if it is read.
#[must_use]
pub fn shown(state: &State) -> Option<&BaseDoc> {
    match &document::visit(state)?.content {
        Content::Base(doc) => Some(doc),
        _ => None,
    }
}

fn shown_mut(state: &mut State) -> Option<&mut BaseDoc> {
    match &mut state.vault.as_mut()?.visit.as_mut()?.content {
        Content::Base(doc) => Some(doc),
        _ => None,
    }
}

/// The screen of the Base shown: its view's kind; a Base not read yet or broken shows as a table.
#[must_use]
pub fn screen(state: &State) -> ScreenId {
    shown(state)
        .and_then(BaseDoc::layout)
        .map_or(ScreenId::BaseTable, Layout::screen)
}

/// The view a Base shows when it opens: the one last shown, else its first.
fn remembered(state: &State, path: &str) -> Option<String> {
    files::ready(state)?.base_views.get(path).cloned()
}

/// Reads the Base shown (its definition and its view), on the query lane: when it is shown, after
/// a write, when the vault changed, and when definition editing ends.
pub fn read(state: &mut State, out: &mut Outbox) {
    let Some(vault) = files::ready(state) else {
        return;
    };
    let (Some(path), Some(visit)) = (vault.current.clone(), vault.visit.as_ref()) else {
        return;
    };
    if visit.kind != FileRowKind::Base || visit.editing() {
        return;
    }
    let session = vault.session;
    let id = visit.id;
    let selected = match &visit.content {
        Content::Base(doc) => doc.selected.clone(),
        _ => None,
    }
    .or_else(|| remembered(state, &path));
    let seq = match shown_mut(state) {
        Some(doc) => {
            doc.seq = doc.seq.saturating_add(1);
            doc.seq
        }
        None => 0,
    };
    out.jobs.push(Job::QueryBase {
        session,
        visit: id,
        path,
        view: selected,
        seq,
        locale: state.config.locale.clone(),
    });
}

/// A query reported back: the Base is shown as read, its open cell and kept columns with it.
pub fn queried(state: &mut State, session: u64, visit: u64, seq: u64, queried: BaseQueried) {
    let Some(shown) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
        .and_then(|vault| vault.visit.as_mut())
        .filter(|shown| shown.id == visit && shown.kind == FileRowKind::Base)
    else {
        return;
    };
    let BaseQueried {
        source,
        writable,
        views,
        selected,
        data,
        draft,
        draft_conflict,
    } = queried;
    // A graph starts where the visit was left (decision 3), or where the graph it replaces was.
    let restore = shown.position.clone().or_else(|| shown.restore.clone());
    let graph = data.as_ref().ok().and_then(|data| data.graph.clone());
    match &mut shown.content {
        Content::Base(doc) => {
            if seq != doc.seq {
                return;
            }
            let left = doc.selected != selected;
            if let Some(graph) = &graph {
                match doc.data().and_then(|data| data.graph.as_ref()) {
                    Some(old) if !left => graph.0.adopt(&old.0),
                    _ => {
                        if let Some(restore) = restore {
                            graph.0.restore(restore);
                        }
                    }
                }
            }
            doc.source = source;
            doc.writable = writable;
            doc.draft = draft;
            doc.draft_conflict = draft_conflict;
            doc.views = views;
            doc.selected = selected;
            if left {
                doc.kept.clear();
                doc.column = None;
                doc.cell = None;
            }
            doc.data = Some(data.map(|data| keep_columns(&mut doc.kept, data)));
            // The cell edited is gone, or no longer editable.
            if let Some(cell) = doc.cell.as_ref()
                && !cell.pending
                && doc
                    .cell(&cell.row, &cell.column)
                    .is_none_or(|found| !found.editable)
            {
                doc.cell = None;
            }
        }
        content => {
            if let (Some(graph), Some(restore)) = (&graph, restore) {
                graph.0.restore(restore);
            }
            let mut doc = BaseDoc {
                source,
                writable,
                views,
                selected,
                data: None,
                cell: None,
                kept: Vec::new(),
                column: None,
                seq: 0,
                draft,
                draft_conflict,
            };
            doc.data = Some(data.map(|data| keep_columns(&mut doc.kept, data)));
            *content = Content::Base(Box::new(doc));
        }
    }
}

/// A board keeps the columns it showed since its view was entered: one a move emptied comes back
/// with no card, where it was (decision 10).
fn keep_columns(kept: &mut Vec<(String, String)>, data: Arc<BaseData>) -> Arc<BaseData> {
    if data.layout != Layout::Kanban {
        kept.clear();
        return data;
    }
    let mut data = Arc::unwrap_or_clone(data);
    for (at, (key, label)) in kept.iter().enumerate() {
        if data.groups.iter().any(|group| group.key() == *key) {
            continue;
        }
        let raw: Value = serde_json::from_str(key).unwrap_or_default();
        // The board's rules, as its other columns hold them, for this column's value.
        let sibling = data.groups.iter().find_map(|group| group.drop.clone());
        let drop = sibling.map(|drop| match drop {
            KanbanDrop::Move { .. } => KanbanDrop::Move {
                folder: raw.as_str().unwrap_or_default().to_owned(),
            },
            KanbanDrop::SetProperty { key, .. } => KanbanDrop::SetProperty {
                key,
                value: (!raw.is_null()).then(|| raw.clone()),
            },
        });
        let target = drop.as_ref().map(|drop| match drop {
            KanbanDrop::Move { folder } => kanban::CardTarget {
                folder: Some(folder.clone()),
                property: None,
            },
            KanbanDrop::SetProperty { key, value } => kanban::CardTarget {
                folder: None,
                property: value.clone().map(|value| (key.clone(), value)),
            },
        });
        let empty = GroupData {
            heading: Some(label.clone()),
            count: 0,
            drop,
            target,
            raw,
            summaries: Vec::new(),
            rows: Vec::new(),
        };
        data.groups.insert(at.min(data.groups.len()), empty);
    }
    kept.clear();
    kept.extend(
        data.groups
            .iter()
            .map(|group| (group.key(), group.heading.clone().unwrap_or_default())),
    );
    Arc::new(data)
}

/// The Base's view.
#[must_use]
pub fn view(state: &State, doc: &BaseDoc) -> BaseView {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let body = match &doc.data {
        None => BaseBody::Loading {
            text: text(TextId::BaseLoading),
        },
        Some(Err(message)) => BaseBody::Error {
            title: text(TextId::BaseError),
            message: message.clone(),
        },
        Some(Ok(data)) if data.layout == Layout::Graph => data.graph.as_ref().map_or_else(
            || BaseBody::Empty {
                text: text(TextId::BaseEmpty),
            },
            |graph| BaseBody::Graph {
                session: graph.0.id(),
            },
        ),
        Some(Ok(data)) if data.groups.is_empty() => BaseBody::Empty {
            text: text(TextId::BaseEmpty),
        },
        Some(Ok(data)) => {
            let grid = grid(state, doc, data);
            match data.layout {
                Layout::Table => BaseBody::Table { grid },
                Layout::List => BaseBody::List {
                    grid,
                    separator: data.separator.clone(),
                    indent: data.indent,
                },
                Layout::Cards => BaseBody::Cards { grid },
                Layout::Kanban => BaseBody::Kanban { grid },
                Layout::Graph => BaseBody::Empty {
                    text: text(TextId::BaseEmpty),
                },
            }
        }
    };
    let cell = doc.cell.as_ref().map(|cell| BaseCellEditor {
        row: cell.row.clone(),
        column: cell.column.clone(),
        text: cell.initial.clone(),
        label: doc
            .data()
            .and_then(|data| data.columns.iter().find(|(key, _)| *key == cell.column))
            .map_or_default(|(_, label)| label.clone()),
        numeric: cell.value.is_number(),
        error: cell.error.clone(),
    });
    let context = files::context(state, screen(state));
    BaseView {
        screen: screen(state),
        view: doc.selected.clone(),
        header: SurfaceView {
            surface: SurfaceId::BaseHeader,
            kind: SurfaceId::BaseHeader.kind(),
            items: catalog::item_models(SurfaceId::BaseHeader, &context)
                .into_iter()
                .map(|mut model| {
                    model.enabled = !doc.views.is_empty();
                    model.resolve_on(SurfaceId::BaseHeader, locale)
                })
                .collect(),
        },
        body,
        cell,
        labels: BaseLabels {
            summary: text(TextId::BaseSummary),
            name: text(TextId::BaseName),
            row_actions: text(TextId::LongPressRowActions),
        },
    }
}

fn grid(state: &State, doc: &BaseDoc, data: &BaseData) -> BaseGrid {
    let locale = &state.config.locale;
    let writable = files::writable(state);
    let summaries = |entries: &[SummaryData]| -> Vec<BaseSummaryView> {
        entries
            .iter()
            .map(|entry| BaseSummaryView {
                key: entry.key.clone(),
                label: entry.label.clone(),
                title: entry.title.clone(),
                text: entry.text.clone(),
            })
            .collect()
    };
    let card = matches!(data.layout, Layout::Cards | Layout::Kanban);
    let groups = data
        .groups
        .iter()
        .map(|group| BaseGroupView {
            key: group.key(),
            heading: group.heading.clone(),
            count: u32::try_from(group.count).unwrap_or(u32::MAX),
            title: group.heading.as_ref().map(|heading| {
                strings::format(
                    TextId::BaseGroupTitle,
                    locale,
                    &[("group", heading), ("count", &group.count.to_string())],
                )
            }),
            summaries: summaries(&group.summaries),
            rows: group
                .rows
                .iter()
                .map(|row| {
                    let title = data
                        .title
                        .and_then(|at| row.cells.get(at))
                        .map(|cell| cell.text.clone())
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| row.name.clone());
                    // A card's muted line: the first column after its title.
                    let line = card
                        .then(|| {
                            row.cells
                                .iter()
                                .enumerate()
                                .find(|(at, _)| Some(*at) != data.title)
                                .map(|(_, cell)| cell.text.clone())
                        })
                        .flatten()
                        .filter(|text| !text.is_empty());
                    BaseRowView {
                        path: row.path.clone(),
                        title,
                        cells: row
                            .cells
                            .iter()
                            .zip(&data.columns)
                            .map(|(cell, (_, label))| BaseCellView {
                                text: cell.text.clone(),
                                editable: cell.editable && writable,
                                label: strings::format(
                                    TextId::BaseCellLabel,
                                    locale,
                                    &[("column", label), ("value", &cell.text)],
                                ),
                            })
                            .collect(),
                        marker: row.marker.clone().filter(|marker| !marker.is_empty()),
                        cover: card.then(|| row.cover.clone()).flatten(),
                        line,
                        movable: row.movable && writable && group.drop.is_some(),
                    }
                })
                .collect(),
        })
        .collect();
    BaseGrid {
        columns: data
            .columns
            .iter()
            .map(|(key, label)| BaseColumnView {
                key: key.clone(),
                label: label.clone(),
            })
            .collect(),
        title_column: data.title.and_then(|at| u32::try_from(at).ok()),
        groups,
        footer: summaries(&data.footer),
        column: doc.column.clone(),
    }
}

/// The marked and enabled state of the Base's bar items: Edit definition needs a writable file,
/// New card a board that can create.
#[must_use]
pub fn bar_enabled(state: &State, command: CommandId) -> Option<bool> {
    let doc = shown(state);
    match command {
        CommandId::BaseEditDefinition => {
            Some(files::writable(state) && doc.is_some_and(|doc| doc.writable))
        }
        CommandId::GraphFit | CommandId::GraphFind => Some(graph(state).is_some()),
        CommandId::KanbanNewCard => Some(
            files::writable(state)
                && doc
                    .and_then(BaseDoc::data)
                    .is_some_and(|data| data.groups.iter().any(|group| group.target.is_some())),
        ),
        _ => None,
    }
}

/// The graph shown, if any: the core thread's handle on `App::graph()`.
#[must_use]
pub fn graph(state: &State) -> Option<Arc<crate::graph::GraphSession>> {
    shown(state)?
        .data()?
        .graph
        .as_ref()
        .map(|graph| Arc::clone(&graph.0))
}

/// Nothing covers the Base: no sheet, no search, no drawer, not in definition editing.
fn on_base(state: &State) -> bool {
    shown(state).is_some()
        && state.sheet.is_none()
        && !state.search_open
        && !state.drawer_open
        && !document::editing(state)
}

/// The Base's own actions.
pub fn action(state: &mut State, action: &crate::view::Action, out: &mut Outbox) {
    use crate::view::Action;
    match action {
        Action::BaseViewSelected { name } => {
            if matches!(state.sheet, Some(Sheet::BaseViews)) {
                state.sheet = None;
            }
            select(state, name, out);
        }
        Action::BaseViewStep { forward } if on_base(state) => {
            let Some(doc) = shown(state) else {
                return;
            };
            if doc.cell.is_some() || doc.views.is_empty() {
                return;
            }
            let count = doc.views.len();
            let at = doc
                .views
                .iter()
                .position(|view| Some(&view.name) == doc.selected.as_ref())
                .unwrap_or_default();
            let next = if *forward {
                at.saturating_add(1).checked_rem(count).unwrap_or_default()
            } else {
                at.checked_sub(1).unwrap_or_else(|| count.saturating_sub(1))
            };
            if let Some(name) = doc.views.get(next).map(|view| view.name.clone()) {
                select(state, &name, out);
            }
        }
        Action::GraphFindQueryChanged { query } => {
            if let Some(Sheet::GraphFind { query: shown, .. }) = state.sheet.as_mut() {
                shown.clone_from(query);
            }
        }
        Action::GraphFindChosen { path } => {
            let Some(Sheet::GraphFind { around, .. }) = state.sheet.take() else {
                return;
            };
            if around.is_some() {
                document::base_row_opened(state, path, out);
            } else if let Some(graph) = graph(state)
                && let Some(index) = graph.node(path).and_then(|i| u32::try_from(i).ok())
            {
                graph.find(index, true);
            }
        }
        Action::GraphNeighboursShown { path } if on_base(state) => {
            if graph(state).is_some_and(|graph| graph.node(path).is_some()) {
                state.sheet = Some(Sheet::GraphFind {
                    query: String::new(),
                    around: Some(path.clone()),
                });
            }
        }
        Action::BaseRowLongPressed { path } if on_base(state) => {
            let kanban = shown(state).and_then(BaseDoc::layout) == Some(Layout::Kanban);
            if shown(state).and_then(|doc| doc.row(path)).is_none() {
                return;
            }
            state.sheet = Some(if kanban {
                Sheet::KanbanMove { path: path.clone() }
            } else {
                Sheet::FileActions { path: path.clone() }
            });
        }
        Action::BaseCellTapped { row, column } if on_base(state) => {
            cell_tapped(state, row, column, out);
        }
        Action::BaseCellCommitted { text } => commit(state, text, out),
        Action::BaseCellCancelled => {
            if let Some(doc) = shown_mut(state)
                && doc.cell.as_ref().is_some_and(|cell| !cell.pending)
            {
                doc.cell = None;
            }
        }
        Action::KanbanCardMoved { row, column } => moved(state, row, column, out),
        Action::KanbanColumnShown { column } => {
            if let Some(doc) = shown_mut(state) {
                doc.column = Some(column.clone());
            }
        }
        _ => {}
    }
}

/// Shows the view `name`, remembered for this Base.
fn select(state: &mut State, name: &str, out: &mut Outbox) {
    let Some(doc) = shown_mut(state) else {
        return;
    };
    if doc.selected.as_deref() == Some(name) || !doc.views.iter().any(|view| view.name == name) {
        return;
    }
    doc.selected = Some(name.to_owned());
    doc.data = None;
    doc.cell = None;
    doc.kept.clear();
    doc.column = None;
    if let Some(vault) = state.vault.as_mut()
        && let Some(path) = vault.current.clone()
    {
        vault.base_views.insert(path, name.to_owned());
    }
    files::remember(state, out);
    read(state, out);
}

fn cell_tapped(state: &mut State, row: &str, column: &str, out: &mut Outbox) {
    if !files::writable(state) {
        return;
    }
    let Some(doc) = shown(state) else {
        return;
    };
    if doc.cell.as_ref().is_some_and(|cell| cell.pending) {
        return;
    }
    let Some(cell) = doc.cell(row, column).filter(|cell| cell.editable).cloned() else {
        return;
    };
    let Some(key) = write_key(column) else {
        return;
    };
    // A boolean toggles at once.
    if let Value::Bool(value) = cell.value {
        if let Some(doc) = shown_mut(state) {
            doc.cell = None;
        }
        write(
            state,
            BaseWrite::SetProperty {
                path: row.to_owned(),
                key,
                value: Some(Value::Bool(!value)),
            },
            WriteFor::Toggle,
            out,
        );
        return;
    }
    if let Some(doc) = shown_mut(state) {
        doc.cell = Some(CellEdit {
            row: row.to_owned(),
            column: column.to_owned(),
            initial: cell.text,
            value: cell.value,
            error: None,
            pending: false,
        });
    }
}

/// The cell's text is committed: unchanged closes it, an invalid value says why, anything else is
/// written.
fn commit(state: &mut State, text: &str, out: &mut Outbox) {
    let Some(cell) = shown(state).and_then(|doc| doc.cell.clone()) else {
        return;
    };
    if cell.pending {
        return;
    }
    let key = write_key(&cell.column);
    if text == cell.initial || key.is_none() {
        if let Some(doc) = shown_mut(state) {
            doc.cell = None;
        }
        return;
    }
    match edited_value(Some(&cell.value), text) {
        Err(error) => {
            if let Some(edit) = shown_mut(state).and_then(|doc| doc.cell.as_mut()) {
                edit.error = Some(error.to_string());
            }
        }
        Ok(value) => {
            if let Some(edit) = shown_mut(state).and_then(|doc| doc.cell.as_mut()) {
                edit.pending = true;
                edit.error = None;
            }
            write(
                state,
                BaseWrite::SetProperty {
                    path: cell.row,
                    key: key.unwrap_or_default(),
                    value,
                },
                WriteFor::Cell,
                out,
            );
        }
    }
}

/// A card goes to the column `column`: a folder board moves the file, a property board writes
/// the column's value.
fn moved(state: &mut State, row: &str, column: &str, out: &mut Outbox) {
    if matches!(state.sheet, Some(Sheet::KanbanMove { .. })) {
        state.sheet = None;
    }
    if !files::writable(state) {
        return;
    }
    let Some(doc) = shown(state) else {
        return;
    };
    let Some((from, card)) = doc.row(row) else {
        return;
    };
    if !card.movable || from.key() == column {
        return;
    }
    let Some(drop) = doc.group(column).and_then(|group| group.drop.clone()) else {
        return;
    };
    let path = card.path.clone();
    // The board shows the column the card went to.
    if let Some(doc) = shown_mut(state) {
        doc.column = Some(column.to_owned());
    }
    match drop {
        KanbanDrop::Move { folder } => files::row_dropped(state, &path, &folder, out),
        KanbanDrop::SetProperty { key, value } => write(
            state,
            BaseWrite::SetProperty { path, key, value },
            WriteFor::Move,
            out,
        ),
    }
}

fn write(state: &State, write: BaseWrite, purpose: WriteFor, out: &mut Outbox) {
    let Some(vault) = files::ready(state).filter(|vault| vault.writable) else {
        return;
    };
    let Some(visit) = vault.visit.as_ref() else {
        return;
    };
    out.jobs.push(Job::WriteBase {
        session: vault.session,
        visit: visit.id,
        write,
        purpose,
    });
}

/// A write reported back: the Base is read again; a failed write says why, in the cell's editor
/// or the new card's sheet, else in a toast.
pub fn written(
    state: &mut State,
    session: u64,
    visit: u64,
    purpose: WriteFor,
    result: Result<Option<String>, String>,
    out: &mut Outbox,
) {
    let current = files::ready(state).is_some_and(|vault| vault.session == session)
        && document::visit(state).is_some_and(|shown| shown.id == visit);
    if !current {
        return;
    }
    match (purpose, result) {
        (WriteFor::Cell, Ok(_)) => {
            if let Some(doc) = shown_mut(state) {
                doc.cell = None;
            }
        }
        (WriteFor::Cell, Err(reason)) => {
            if let Some(cell) = shown_mut(state).and_then(|doc| doc.cell.as_mut()) {
                cell.pending = false;
                cell.error = Some(reason);
            }
        }
        (WriteFor::Card, Ok(_)) => {
            if matches!(state.sheet, Some(Sheet::NewCard { .. })) {
                state.sheet = None;
            }
        }
        (WriteFor::Card, Err(reason)) => {
            if let Some(Sheet::NewCard { error, pending, .. }) = state.sheet.as_mut() {
                *error = Some(reason);
                *pending = false;
            }
        }
        (WriteFor::Toggle | WriteFor::Move, Ok(_)) => {}
        (WriteFor::Toggle | WriteFor::Move, Err(reason)) => {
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
    }
    read(state, out);
}

/// The bar's and the header's commands: Views, New card, Edit definition. False when `id` is none
/// of them.
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) -> bool {
    let _ = out;
    match id {
        CommandId::BaseViews => {
            if on_base(state) && shown(state).is_some_and(|doc| !doc.views.is_empty()) {
                state.sheet = Some(Sheet::BaseViews);
            }
            true
        }
        CommandId::KanbanNewCard => {
            if on_base(state) && bar_enabled(state, id) == Some(true) {
                let column = shown(state).and_then(|doc| {
                    let data = doc.data()?;
                    doc.column
                        .as_ref()
                        .and_then(|key| doc.group(key))
                        .filter(|group| group.target.is_some())
                        .or_else(|| data.groups.iter().find(|group| group.target.is_some()))
                        .map(GroupData::key)
                });
                if let Some(column) = column {
                    state.sheet = Some(Sheet::NewCard {
                        column,
                        error: None,
                        pending: false,
                    });
                }
            }
            true
        }
        CommandId::BaseEditDefinition => {
            if on_base(state) && bar_enabled(state, id) == Some(true) {
                edit_definition(state);
            }
            true
        }
        CommandId::GraphFit => {
            if on_base(state)
                && let Some(graph) = graph(state)
            {
                graph.fit();
            }
            true
        }
        CommandId::GraphFind => {
            if on_base(state) && graph(state).is_some() {
                state.sheet = Some(Sheet::GraphFind {
                    query: String::new(),
                    around: None,
                });
            }
            true
        }
        _ => false,
    }
}

/// Edit definition: the Base's YAML in the editor, keyboard up.
fn edit_definition(state: &mut State) {
    if let Some(doc) = shown_mut(state) {
        doc.cell = None;
    }
    state.next_generation = state.next_generation.saturating_add(1);
    let generation = state.next_generation;
    if let Some(visit) = state.vault.as_mut().and_then(|vault| vault.visit.as_mut()) {
        visit.mode = document::Mode::Editing {
            generation,
            caret: None,
            focus: true,
        };
    }
}

/// Return in the new card's sheet: the note is created in its column.
pub fn sheet_submitted(state: &mut State, text: &str, out: &mut Outbox) -> bool {
    let Some(Sheet::NewCard {
        column, pending, ..
    }) = state.sheet.as_ref()
    else {
        return false;
    };
    if *pending {
        return true;
    }
    let column = column.clone();
    let title = match text.trim() {
        "" => strings::text(TextId::BaseNewCardDefault, &state.config.locale).to_owned(),
        title => title.to_owned(),
    };
    if !crate::vault::valid_name(&title) {
        let error = strings::text(TextId::ErrorNameInvalid, &state.config.locale).to_owned();
        if let Some(Sheet::NewCard { error: shown, .. }) = state.sheet.as_mut() {
            *shown = Some(error);
        }
        return true;
    }
    let Some((target, folder)) = shown(state).and_then(|doc| {
        let target = doc.group(&column)?.target.clone()?;
        Some((target, doc.data()?.create_folder.clone()))
    }) else {
        state.sheet = None;
        return true;
    };
    if let Some(Sheet::NewCard { pending, .. }) = state.sheet.as_mut() {
        *pending = true;
    }
    write(
        state,
        BaseWrite::CreateCard {
            folder: target.folder.unwrap_or(folder),
            title,
            property: target.property,
        },
        WriteFor::Card,
        out,
    );
    true
}

/// The Views, Move to… and New card sheets.
#[must_use]
pub fn sheet_view(state: &State, sheet: &Sheet) -> Option<SheetView> {
    let locale = &state.config.locale;
    let doc = shown(state)?;
    match sheet {
        Sheet::BaseViews => Some(SheetView::BaseViews {
            title: strings::text(TextId::CommandBaseViews, locale).to_owned(),
            views: doc
                .views
                .iter()
                .map(|view| BaseViewChoice {
                    name: view.name.clone(),
                    icon: view.layout.icon(),
                    selected: doc.selected.as_ref() == Some(&view.name),
                })
                .collect(),
        }),
        Sheet::KanbanMove { path } => {
            let (from, card) = doc.row(path)?;
            let columns = if card.movable && files::writable(state) {
                doc.data()?
                    .groups
                    .iter()
                    .filter(|group| group.drop.is_some())
                    .map(|group| KanbanChoice {
                        key: group.key(),
                        label: group.heading.clone().unwrap_or_default(),
                        enabled: group.key() != from.key(),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let title = doc
                .data()
                .and_then(|data| data.title)
                .and_then(|at| card.cells.get(at))
                .map(|cell| cell.text.clone())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| card.name.clone());
            Some(SheetView::KanbanMove {
                title,
                path: path.clone(),
                move_title: strings::text(TextId::KanbanMoveTo, locale).to_owned(),
                columns,
                actions: files::file_actions(state),
            })
        }
        Sheet::GraphFind { query, around } => {
            let graph = doc.data()?.graph.as_ref()?;
            let model = graph.0.model();
            let among = around
                .as_ref()
                .and_then(|path| graph.0.node(path))
                .map(|index| crate::graph::neighbours(&model, index));
            let rows: Vec<GraphFindRow> = crate::graph::find(&model, query, among.as_deref())
                .into_iter()
                .filter_map(|index| model.nodes.get(index))
                .map(|node| GraphFindRow {
                    path: node.path.clone(),
                    label: node.label.clone(),
                })
                .collect();
            Some(SheetView::GraphFind {
                title: strings::text(TextId::GraphFindTitle, locale).to_owned(),
                query: query.clone(),
                empty: rows
                    .is_empty()
                    .then(|| strings::text(TextId::BaseEmpty, locale).to_owned()),
                rows,
            })
        }
        Sheet::NewCard { column, error, .. } => {
            let label = doc
                .group(column)
                .and_then(|group| group.heading.clone())
                .unwrap_or_default();
            Some(SheetView::Name {
                title: strings::format(TextId::KanbanNewCardIn, locale, &[("column", &label)]),
                text: String::new(),
                selection_start: 0,
                selection_end: 0,
                error: error.clone(),
            })
        }
        _ => None,
    }
}

/// The vault changed: the Base shown is read again, unless its definition is in editing.
pub fn vault_changed(state: &mut State, session: u64, out: &mut Outbox) {
    if files::ready(state).is_some_and(|vault| vault.session == session) && shown(state).is_some() {
        read(state, out);
    }
}

/// Whether `path` is a Base file.
#[must_use]
pub fn is_base(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("base"))
}

/// Back or Escape with a cell in editing: the editor closes, nothing written. False when no cell
/// is in editing.
pub fn cancel_cell(state: &mut State) -> bool {
    match shown_mut(state) {
        Some(doc) if doc.cell.as_ref().is_some_and(|cell| !cell.pending) => {
            doc.cell = None;
            true
        }
        _ => false,
    }
}
