//! Immutable, paged Base results. A request never reads note files to render rows.
use crate::{Destination, IndexState, MobileCatalog, files::LinkPaths};
use datalith_core::{
    base::{BaseDefinition, BaseView, DisplayProperty, ListMarkers, TableRowHeight, ViewType},
    file_types::FileKind,
    filter::PropertyPath,
};
use datalith_vault::base::{self, BaseItem, BaseRow, BaseSnapshot, SummaryDisplay};
use serde_json::Value;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

mod cards;
mod definition;
mod edit;
mod graph;
pub use graph::*;

pub use cards::{BaseCardLayout, BoardColumn};
use definition::issue;
pub use definition::{property_issue, validate_base};
pub use edit::BaseEdit;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseState {
    Loading,
    Ready,
    Empty,
    Invalid,
    UnknownView,
    Error,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseKind {
    Table,
    List,
    Cards,
    Kanban,
    Graph,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseViewName {
    pub name: String,
    pub kind: BaseKind,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseIssue {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseColumn {
    pub source: String,
    pub label: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseSummary {
    pub source: String,
    pub label: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseGroup {
    pub label: String,
    pub offset: u32,
    pub count: u32,
    pub summaries: Vec<BaseSummary>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseInfo {
    pub selected: u32,
    pub columns: Vec<BaseColumn>,
    pub total: u64,
    pub omitted: u64,
    pub count: u32,
    pub group_by: Option<String>,
    pub group_count: u32,
    pub summaries: Vec<BaseSummary>,
    pub markers: Option<String>,
    pub indent_properties: bool,
    pub separators: Option<String>,
    pub row_height: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseValueType {
    Empty,
    Text,
    Number,
    Boolean,
    List,
    Object,
}

#[derive(Debug, uniffi::Record)]
pub struct BaseLink {
    pub label: String,
    pub destination: Destination,
}

#[derive(Debug, uniffi::Record)]
pub struct BaseCell {
    pub value_type: BaseValueType,
    pub text: String,
    pub raw: String,
    pub editable: bool,
    pub links: Vec<BaseLink>,
}

#[derive(Debug, uniffi::Record)]
pub struct BaseRecord {
    pub image: Option<Destination>,
    pub index: u32,
    pub path: String,
    pub cells: Vec<BaseCell>,
}

struct ResultSet {
    graph: Option<Arc<MobileGraph>>,
    snapshot: BaseSnapshot,
    groups: Vec<BaseGroup>,
    board: Vec<cards::Target>,
    paths: LinkPaths,
    writable: bool,
}

struct Outcome {
    views: Vec<BaseViewName>,
    data: Result<Box<ResultSet>, (BaseState, BaseIssue)>,
}

#[derive(uniffi::Object)]
pub struct BaseRequest {
    catalog: Arc<MobileCatalog>,
    cancelled: Arc<AtomicBool>,
    outcome: Arc<OnceLock<Outcome>>,
}

impl Drop for BaseRequest {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn base_view(
        self: Arc<Self>,
        source: String,
        selected_name: Option<String>,
    ) -> Arc<BaseRequest> {
        self.query_view(source, selected_name, false)
    }

    #[must_use]
    pub fn graph_view(
        self: Arc<Self>,
        source: String,
        selected_name: Option<String>,
    ) -> Arc<BaseRequest> {
        self.query_view(source, selected_name, true)
    }
}

impl MobileCatalog {
    fn query_view(
        self: Arc<Self>,
        source: String,
        selected_name: Option<String>,
        allow_graph: bool,
    ) -> Arc<BaseRequest> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(OnceLock::new());
        let request = Arc::new(BaseRequest {
            catalog: self.clone(),
            cancelled: cancelled.clone(),
            outcome: outcome.clone(),
        });
        let worker = std::thread::Builder::new()
            .name("mobile-base".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    compute(
                        &self,
                        &source,
                        selected_name.as_deref(),
                        &cancelled,
                        allow_graph,
                    )
                }))
                .unwrap_or_else(|_| Outcome::failed("Base query failed".into()));
                if !cancelled.load(Ordering::Acquire) {
                    let _ = outcome.set(result);
                }
            });
        if let Err(error) = worker {
            let _ = request.outcome.set(Outcome::failed(error.to_string()));
        }
        request
    }
}

impl Outcome {
    fn failed(message: String) -> Self {
        Self {
            views: vec![],
            data: Err((BaseState::Error, issue("", message))),
        }
    }
}

fn compute(
    catalog: &MobileCatalog,
    source: &str,
    selected: Option<&str>,
    cancelled: &AtomicBool,
    allow_graph: bool,
) -> Outcome {
    let definition = match datalith_vault::VaultCatalog::parse_base(source) {
        Ok(d) => d,
        Err(error) => {
            let message = format!("{error:#}");
            let state = if message.contains(".type: unknown variant") {
                BaseState::UnknownView
            } else {
                BaseState::Invalid
            };
            return Outcome {
                views: vec![],
                data: Err((state, issue(source, message))),
            };
        }
    };
    let views = definition
        .views
        .iter()
        .map(|view| BaseViewName {
            name: view.name.clone(),
            kind: match view.view_type {
                ViewType::Table => BaseKind::Table,
                ViewType::List => BaseKind::List,
                ViewType::Cards => BaseKind::Cards,
                ViewType::Kanban => BaseKind::Kanban,
                ViewType::Graph => BaseKind::Graph,
            },
        })
        .collect();
    let data = load(catalog, definition, selected, cancelled, allow_graph)
        .map(Box::new)
        .map_err(|(state, message)| (state, issue(source, message)));
    Outcome { views, data }
}

fn load(
    catalog: &MobileCatalog,
    definition: BaseDefinition,
    selected: Option<&str>,
    cancelled: &AtomicBool,
    allow_graph: bool,
) -> Result<ResultSet, (BaseState, String)> {
    let view = definition
        .views
        .iter()
        .find(|v| selected.is_none_or(|name| name == v.name))
        .ok_or_else(|| (BaseState::UnknownView, "View not found".into()))?;
    if !allow_graph && view.view_type == ViewType::Graph {
        return Err((BaseState::UnknownView, "Graph view".into()));
    }
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err((BaseState::Cancelled, String::new()));
        }
        match catalog.state() {
            IndexState::Loading => std::thread::sleep(std::time::Duration::from_millis(20)),
            IndexState::Error => {
                return Err((BaseState::Error, "No Vault Catalog is available".into()));
            }
            _ => break,
        }
    }
    let snapshot = base::editable_snapshot(definition, selected, &catalog.index, cancelled)
        .map_err(|e| (BaseState::Error, format!("{e:#}")))?;
    let mut offset = 0;
    let mut groups = Vec::new();
    for item in &snapshot.items {
        if let BaseItem::Header { label, count, .. } = item {
            groups.push(BaseGroup {
                label: label.clone(),
                offset,
                count: number(*count),
                summaries: summaries(snapshot.group_summaries_for(label)),
            });
            offset = offset.saturating_add(number(*count));
        }
    }
    let mut result = ResultSet {
        graph: MobileGraph::from_base(&snapshot),
        board: vec![],
        snapshot,
        groups,
        paths: catalog.link_paths(),
        writable: catalog.session.as_ref().is_some_and(|s| !s.read_only),
    };
    result.board = result.targets();
    Ok(result)
}

fn number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
fn summaries(values: &[SummaryDisplay]) -> Vec<BaseSummary> {
    values
        .iter()
        .map(|v| BaseSummary {
            source: v.source.clone(),
            label: v.label.clone(),
            title: v.title.clone(),
            text: v.text.clone(),
        })
        .collect()
}

impl BaseRequest {
    fn result(&self) -> Option<&Outcome> {
        self.outcome
            .get()
            .filter(|_| !self.cancelled.load(Ordering::Acquire))
    }
    fn data(&self) -> Option<&ResultSet> {
        self.result()?.data.as_deref().ok()
    }
}

#[uniffi::export]
impl BaseRequest {
    #[must_use]
    pub fn graph(&self) -> Option<Arc<MobileGraph>> {
        self.data()?.graph.clone()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    #[must_use]
    pub fn state(&self) -> BaseState {
        if self.cancelled.load(Ordering::Acquire) {
            return BaseState::Cancelled;
        }
        match self.outcome.get().map(|o| &o.data) {
            None => BaseState::Loading,
            Some(Err((state, _))) => *state,
            Some(Ok(set))
                if set.snapshot.rows.is_empty() || set.graph.as_ref().is_some_and(|g| g.empty) =>
            {
                BaseState::Empty
            }
            Some(Ok(_)) => BaseState::Ready,
        }
    }
    #[must_use]
    pub fn issue(&self) -> Option<BaseIssue> {
        self.result()?.data.as_ref().err().map(|(_, i)| i.clone())
    }
    #[must_use]
    pub fn views(&self) -> Vec<BaseViewName> {
        self.result().map_or_default(|r| r.views.clone())
    }
    #[must_use]
    pub fn info(&self) -> Option<BaseInfo> {
        let data = self.data()?;
        let s = &data.snapshot;
        let view = data.view()?;
        let list = view.as_list();
        Some(BaseInfo {
            selected: number(s.view_index),
            columns: view
                .order
                .iter()
                .map(|p| BaseColumn {
                    source: p.source.clone(),
                    label: s.definition.display_label(p).into_owned(),
                })
                .collect(),
            total: u64::try_from(s.total).unwrap_or(u64::MAX),
            omitted: u64::try_from(s.omitted).unwrap_or(u64::MAX),
            count: number(s.rows.len()),
            group_by: view.group_by.as_ref().map(|g| g.property.source.clone()),
            group_count: number(data.groups.len()),
            summaries: summaries(&s.summaries),
            markers: list.map(|l| {
                match l.markers {
                    ListMarkers::Bullets => "bullets",
                    ListMarkers::Numbers => "numbers",
                    ListMarkers::None => "none",
                }
                .into()
            }),
            indent_properties: list.is_some_and(|l| l.indent_properties),
            separators: list.map(|l| l.separators.clone()),
            row_height: view.as_table().map(|t| {
                match t.row_height {
                    TableRowHeight::Short => "short",
                    TableRowHeight::Medium => "medium",
                    TableRowHeight::Tall => "tall",
                    TableRowHeight::ExtraTall => "extra tall",
                }
                .into()
            }),
        })
    }
    #[must_use]
    pub fn groups(&self, offset: u32, count: u32) -> Vec<BaseGroup> {
        self.data()
            .map_or_default(|d| window(&d.groups, offset, count).to_vec())
    }
    #[must_use]
    pub fn rows(&self, offset: u32, count: u32) -> Vec<BaseRecord> {
        let Some(data) = self.data() else {
            return vec![];
        };
        let Some(view) = data.view() else {
            return vec![];
        };
        window(&data.snapshot.rows, offset, count)
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let path = base::path_text(&row.path);
                BaseRecord {
                    image: data.image(view, row, &path),
                    index: offset.saturating_add(number(i)),
                    cells: view
                        .order
                        .iter()
                        .map(|p| data.cell(row, p, &path))
                        .collect(),
                    path,
                }
            })
            .collect()
    }
}

/// Keep the request's original row indices when filtering and sorting a section.
#[uniffi::export]
#[must_use]
pub fn visible_base_rows(
    mut rows: Vec<BaseRecord>,
    query: &str,
    filter: Option<u32>,
    value: &str,
    sort: Option<u32>,
    descending: bool,
) -> Vec<BaseRecord> {
    use crate::search::folded;
    let query = folded(query);
    let value = folded(value);
    if let Some(column) = filter
        .and_then(|i| usize::try_from(i).ok())
        .filter(|_| !value.is_empty())
    {
        rows.retain(|row| {
            row.cells
                .get(column)
                .is_some_and(|cell| folded(&cell.text).contains(&value))
        });
    }
    if !query.is_empty() {
        rows.retain(|row| {
            folded(&row.path).contains(&query)
                || row
                    .cells
                    .iter()
                    .any(|cell| folded(&cell.text).contains(&query))
        });
    }
    if let Some(column) = sort.and_then(|i| usize::try_from(i).ok()) {
        rows.sort_by(|a, b| {
            let order = match (a.cells.get(column), b.cells.get(column)) {
                (Some(left), Some(right)) => {
                    match (left.raw.parse::<f64>(), right.raw.parse::<f64>()) {
                        (Ok(x), Ok(y)) => x.total_cmp(&y),
                        (Ok(_), _) => std::cmp::Ordering::Less,
                        (_, Ok(_)) => std::cmp::Ordering::Greater,
                        _ => folded(&left.text).cmp(&folded(&right.text)),
                    }
                }
                _ => std::cmp::Ordering::Equal,
            };
            if descending { order.reverse() } else { order }
        });
    }
    rows
}

fn window<T>(items: &[T], offset: u32, count: u32) -> &[T] {
    let rest = items
        .get(usize::try_from(offset).unwrap_or(usize::MAX)..)
        .unwrap_or_default();
    rest.get(..usize::try_from(count.min(128)).unwrap_or_default())
        .unwrap_or(rest)
}

impl ResultSet {
    fn view(&self) -> Option<&BaseView> {
        self.snapshot.definition.views.get(self.snapshot.view_index)
    }
    fn value<'a>(&'a self, row: &'a BaseRow, p: &DisplayProperty) -> Option<&'a Value> {
        if let PropertyPath::Note(parts) = &p.path {
            let properties = self.snapshot.projection_value(row, "file.properties")?;
            parts.iter().try_fold(properties, |v, key| v.get(key))
        } else {
            self.snapshot.projection_value(row, &p.source)
        }
    }
    fn cell(&self, row: &BaseRow, p: &DisplayProperty, path: &str) -> BaseCell {
        let value = self.value(row, p).unwrap_or(&Value::Null);
        let (value_type, raw) = value_parts(value);
        let mut text = if value.is_boolean() {
            raw.clone()
        } else {
            base::cell_display_text(&self.snapshot, row, p)
        };
        let links = if p.source == "file.name" {
            vec![BaseLink {
                label: text.clone(),
                destination: Destination::Local {
                    path: path.to_owned(),
                },
            }]
        } else if p.source == "file.links" {
            value
                .as_str()
                .into_iter()
                .flat_map(|s| s.split(", "))
                .map(|target| BaseLink {
                    label: base::file_name(std::path::Path::new(target))
                        .unwrap_or(target)
                        .to_owned(),
                    destination: Destination::Local {
                        path: target.to_owned(),
                    },
                })
                .collect()
        } else if let Some((label, target)) = base::wikilink_parts(value) {
            text.clone_from(&label);
            vec![BaseLink {
                label,
                destination: self.destination(path, target),
            }]
        } else {
            vec![]
        };
        let editable = self.editable(row, p);
        BaseCell {
            value_type,
            text,
            raw,
            editable,
            links,
        }
    }
    fn editable(&self, row: &BaseRow, p: &DisplayProperty) -> bool {
        let value = self.value(row, p).unwrap_or(&Value::Null);
        self.writable
            && matches!(&p.path,PropertyPath::Note(parts) if parts.len()==1)
            && base::editable_source(
                &p.source,
                FileKind::for_path(&row.path).is_some_and(|k| k.capabilities().yaml_frontmatter),
            )
            && !matches!(value, Value::Object(_) | Value::Array(_))
    }
    fn destination(&self, path: &str, target: String) -> Destination {
        if datalith_core::markdown::is_external_url(&target) {
            return Destination::External { url: target };
        }
        self.paths
            .resolve(path, &target)
            .map_or(Destination::Missing { target }, |path| Destination::Local {
                path,
            })
    }
}

fn value_parts(value: &Value) -> (BaseValueType, String) {
    let value_type = match value {
        Value::Null => BaseValueType::Empty,
        Value::Bool(_) => BaseValueType::Boolean,
        Value::Number(_) => BaseValueType::Number,
        Value::String(_) => BaseValueType::Text,
        Value::Array(_) => BaseValueType::List,
        Value::Object(_) => BaseValueType::Object,
    };
    let raw = match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    };
    (value_type, raw)
}
