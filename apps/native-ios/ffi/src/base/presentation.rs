use datalith_core::base::{
    BaseDefinition, BaseView, CardImageFit, DisplayProperty, ListMarkers, TableRowHeight, ViewKind,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use super::cells::{format_scalar_text, wikilink_parts};
use super::snapshot::{BaseRow, Projection, file_name, path_text, snapshot_group_key_label};
use super::{BaseViewInfo, GraphSnapshot, graph};
use crate::Vault;

/// Measures the widest single line in the active interface font, in points.
/// Each call batches one column's distinct header and cell lines.
// Source: crates/datalith-ui/src/viewers/base/table.rs (measure_text).
#[uniffi::export(callback_interface)]
pub trait BaseTextMetrics: Send + Sync {
    fn widest_line(&self, lines: Vec<String>) -> f32;
}

// Source: crates/datalith-ui/src/viewers/base/table.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseColumn {
    pub source: String,
    pub label: String,
    pub width: f32,
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseSummary {
    pub source: String,
    pub label: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseCellKind {
    Null,
    Boolean,
    Number,
    Text,
    Array,
    Object,
}

impl From<&Value> for BaseCellKind {
    fn from(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(_) => Self::Boolean,
            Value::Number(_) => Self::Number,
            Value::String(_) => Self::Text,
            Value::Array(_) => Self::Array,
            Value::Object(_) => Self::Object,
        }
    }
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseLink {
    pub label: String,
    pub target: String,
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseCell {
    pub display: String,
    /// Lossless JSON, including quotes on strings. Kind is available without decoding it.
    pub raw_json: String,
    pub kind: BaseCellKind,
    pub editable: bool,
    pub links: Vec<BaseLink>,
}

// Source: crates/datalith-ui/src/viewers/base/cards/mod.rs and kanban.rs
#[derive(Debug, uniffi::Record)]
pub struct BaseCard {
    pub cover: Option<String>,
    pub name: String,
    /// Indices into this row's cells. The gallery's muted line is the first of these.
    pub fields: Vec<u32>,
    pub movable: bool,
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
#[derive(Debug, uniffi::Record)]
pub struct BaseViewRow {
    pub path: String,
    pub name: String,
    pub cells: Vec<BaseCell>,
    pub card: Option<BaseCard>,
}

/// Groups (kanban columns) partition rows into contiguous slices in desktop order.
// Source: crates/datalith-ui/src/viewers/base/{snapshot,kanban}.rs
#[derive(Debug, uniffi::Record)]
pub struct BaseGroup {
    pub label: String,
    pub raw_json: String,
    pub start: u32,
    pub count: u32,
    pub summaries: Vec<BaseSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseMarkers {
    Bullets,
    Numbers,
    None,
}

/// Indices address the snapshot's groups and rows. A summary with no group uses
/// the snapshot footer. Ordinals restart with each group.
// Source: crates/datalith-ui/src/viewers/base/list.rs (ListItem and list_items).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BaseListItem {
    Header { group: u32 },
    Row { row: u32, ordinal: u32 },
    Summary { group: Option<u32> },
}

// Source: crates/datalith-ui/src/viewers/base/list.rs (list_items).
fn list_items(groups: &[BaseGroup], projection: &Projection) -> Vec<BaseListItem> {
    let mut items = Vec::with_capacity(projection.rows.len());
    if groups.is_empty() {
        if !projection.summaries.is_empty() {
            items.push(BaseListItem::Summary { group: None });
        }
        items.extend(
            (0..u32::try_from(projection.rows.len()).unwrap_or(u32::MAX))
                .map(|row| BaseListItem::Row { row, ordinal: row }),
        );
    }
    for (index, group) in groups.iter().enumerate() {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        items.push(BaseListItem::Header { group: index });
        if !group.summaries.is_empty() {
            items.push(BaseListItem::Summary { group: Some(index) });
        }
        items.extend((0..group.count).map(|ordinal| BaseListItem::Row {
            row: group.start.saturating_add(ordinal),
            ordinal,
        }));
    }
    items
}

// Source: crates/datalith-ui/src/viewers/base/{list,table,cards/mod,kanban,graph/mod}.rs
#[derive(Debug, uniffi::Enum)]
pub enum BaseLayout {
    Table {
        row_height: f32,
    },
    List {
        items: Vec<BaseListItem>,
        markers: BaseMarkers,
        indent_properties: bool,
        separator: String,
    },
    Cards {
        card_width: f32,
        aspect_ratio: f32,
        crop: bool,
    },
    Kanban {
        group_source: String,
        column_width: f32,
        aspect_ratio: f32,
        crop: bool,
        can_create: bool,
    },
    Graph {
        graph: Arc<GraphSnapshot>,
    },
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
#[derive(Debug, uniffi::Record)]
pub struct BaseViewSnapshot {
    pub view: BaseViewInfo,
    pub layout: BaseLayout,
    pub columns: Vec<BaseColumn>,
    pub groups: Vec<BaseGroup>,
    pub rows: Vec<BaseViewRow>,
    pub summaries: Vec<BaseSummary>,
    pub total: u64,
    pub omitted: u64,
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs (editable_source).
pub(super) fn note_source(source: &str) -> bool {
    !source.starts_with("file.") && !source.starts_with("formula.")
}

pub(super) fn writable_row(vault: &Vault, path: &Path) -> bool {
    vault
        .file(&path_text(path))
        .is_ok_and(|file| file.metadata().is_ok_and(|m| !m.permissions().readonly()))
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs (render_editable_cell).
pub(super) fn editable(source: &str, value: &Value, can_edit_properties: bool) -> bool {
    can_edit_properties
        && note_source(source)
        && !matches!(value, Value::Array(_) | Value::Object(_))
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs (render_property_cell).
fn cell(
    property: &DisplayProperty,
    projection: &Projection,
    row: &BaseRow,
    can_edit: bool,
    inline: bool,
) -> BaseCell {
    let source = &property.source;
    let value = projection.value(row, source);
    let editable = editable(source, value, can_edit);
    let mut links = Vec::new();
    if source == "file.name" {
        links.push(BaseLink {
            label: file_name(&row.path).unwrap_or_default().into(),
            target: path_text(&row.path),
        });
    } else if source == "file.links" {
        links.extend(
            value
                .as_str()
                .into_iter()
                .flat_map(|text| text.split(", "))
                .filter(|target| !target.is_empty())
                .map(|target| BaseLink {
                    label: file_name(Path::new(target)).unwrap_or(target).to_owned(),
                    target: target.into(),
                }),
        );
    } else if !(editable && inline)
        && let Some((label, target)) = wikilink_parts(value)
    {
        links.push(BaseLink { label, target });
    }
    let display = if links.is_empty() {
        format_scalar_text(value)
    } else {
        links
            .iter()
            .map(|link| link.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    BaseCell {
        display,
        kind: value.into(),
        raw_json: value.to_string(),
        links,
        editable,
    }
}

// Source: crates/datalith-ui/src/viewers/base/{cards/mod,kanban}.rs
fn present_row(
    vault: &Vault,
    writable_vault: bool,
    view: &BaseView,
    projection: &Projection,
    row: &BaseRow,
) -> BaseViewRow {
    let writable = writable_vault && writable_row(vault, &row.path);
    let can_edit = writable && vault.catalog.has_yaml_frontmatter(&row.path);
    let name = file_name(&row.path).unwrap_or_default().to_owned();
    let cells: Vec<_> = view
        .order
        .iter()
        .map(|property| {
            cell(
                property,
                projection,
                row,
                can_edit,
                view.as_table().is_some() || view.as_list().is_some(),
            )
        })
        .collect();
    let image = view
        .as_cards()
        .map(|c| &c.image)
        .or_else(|| view.as_kanban().map(|k| &k.image));
    let card = image.map(|image| {
        let properties = view
            .order
            .iter()
            .enumerate()
            .filter(|(_, property)| image.as_ref().is_none_or(|i| i.source != property.source));
        let title = if view.as_kanban().is_some() {
            properties.clone().next()
        } else {
            properties
                .clone()
                .find(|(_, property)| matches!(property.source.as_str(), "file.name" | "title"))
        }
        .map(|(i, _)| i);
        BaseCard {
            cover: row.image.clone(),
            name: title
                .and_then(|i| cells.get(i))
                .map_or_else(|| name.clone(), |c| c.display.clone()),
            fields: properties
                .filter(|(i, _)| Some(*i) != title)
                .filter_map(|(i, _)| u32::try_from(i).ok())
                .collect(),
            movable: view.as_kanban().is_some_and(|config| {
                let source = &config.group.property.source;
                (source == "file.folder" && writable) || (note_source(source) && can_edit)
            }),
        }
    });
    BaseViewRow {
        path: path_text(&row.path),
        name,
        cells,
        card,
    }
}

// Source: crates/datalith-ui/src/viewers/base/table.rs (column_widths, table_cell_text).
fn columns(
    definition: &BaseDefinition,
    view: &BaseView,
    projection: &Projection,
    metrics: &dyn BaseTextMetrics,
) -> Vec<BaseColumn> {
    view.order
        .iter()
        .map(|property| {
            let source = &property.source;
            let label = definition.display_label(property).into_owned();
            let width = if view.as_table().is_some() || view.as_list().is_some() {
                let mut lines: BTreeSet<String> =
                    label.split(['\r', '\n']).map(str::to_owned).collect();
                for row in &projection.rows {
                    let text = match source.as_str() {
                        "file.name" => file_name(&row.path).unwrap_or_default().into(),
                        "file.links" => row.links.join("  "),
                        _ => format_scalar_text(projection.value(row, source)),
                    };
                    lines.extend(text.split(['\r', '\n']).map(str::to_owned));
                }
                (metrics.widest_line(lines.into_iter().collect()).max(0.0) + 32.0)
                    .clamp(128.0, 512.0)
            } else {
                128.0
            };
            BaseColumn {
                source: source.clone(),
                label,
                width,
            }
        })
        .collect()
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs and kanban.rs (build_columns).
pub(super) fn groups(view: &BaseView, projection: &Projection) -> Vec<BaseGroup> {
    let Some(group) = &view.group_by else {
        return Vec::new();
    };
    let mut groups = Vec::<BaseGroup>::new();
    for (index, row) in projection.rows.iter().enumerate() {
        let raw = projection.value(row, &group.property.source);
        let label = row
            .group_label
            .clone()
            .unwrap_or_else(|| snapshot_group_key_label(Some(raw)));
        if let Some(last) = groups.last_mut()
            && last.label == label
        {
            last.count = last.count.saturating_add(1);
        } else {
            groups.push(BaseGroup {
                summaries: projection
                    .group_summaries
                    .get(&label)
                    .cloned()
                    .unwrap_or_default(),
                label,
                raw_json: raw.to_string(),
                start: u32::try_from(index).unwrap_or(u32::MAX),
                count: 1,
            });
        }
    }
    groups
}

// Source: crates/datalith-ui/src/viewers/base/{mod,list,table,kanban,cards/mod}.rs
pub(super) fn present(
    vault: &Vault,
    definition: &BaseDefinition,
    view: &BaseView,
    projection: Projection,
    metrics: &dyn BaseTextMetrics,
) -> BaseViewSnapshot {
    let groups = groups(view, &projection);
    let layout = match &view.kind {
        ViewKind::Table(t) => BaseLayout::Table {
            row_height: match t.row_height {
                TableRowHeight::Short | TableRowHeight::Medium => 44.0,
                TableRowHeight::Tall => 56.0,
                TableRowHeight::ExtraTall => 80.0,
            },
        },
        ViewKind::List(l) => BaseLayout::List {
            items: list_items(&groups, &projection),
            markers: match l.markers {
                ListMarkers::None => BaseMarkers::None,
                ListMarkers::Numbers => BaseMarkers::Numbers,
                ListMarkers::Bullets => BaseMarkers::Bullets,
            },
            indent_properties: l.indent_properties,
            separator: l.separators.clone(),
        },
        ViewKind::Cards(c) => BaseLayout::Cards {
            card_width: c.card_size,
            aspect_ratio: c.image_aspect_ratio,
            crop: c.image_fit == CardImageFit::Cover,
        },
        ViewKind::Kanban(k) => BaseLayout::Kanban {
            group_source: k.group.property.source.clone(),
            column_width: k.column_width,
            aspect_ratio: k.image_aspect_ratio,
            crop: k.image_fit == CardImageFit::Cover,
            can_create: vault.writable()
                && (k.group.property.source == "file.folder"
                    || note_source(&k.group.property.source)),
        },
        ViewKind::Graph(g) => BaseLayout::Graph {
            graph: Arc::new(graph::build(g, &projection.rows)),
        },
    };
    let writable_vault = vault.writable();
    let rows = if view.as_graph().is_some() {
        Vec::new()
    } else {
        projection
            .rows
            .iter()
            .map(|row| present_row(vault, writable_vault, view, &projection, row))
            .collect()
    };
    BaseViewSnapshot {
        view: BaseViewInfo {
            name: view.name.clone(),
            kind: view.view_type.into(),
        },
        layout,
        columns: if view.as_graph().is_some() {
            Vec::new()
        } else {
            columns(definition, view, &projection, metrics)
        },
        groups,
        rows,
        omitted: u64::try_from(projection.total.saturating_sub(projection.rows.len()))
            .unwrap_or(u64::MAX),
        total: u64::try_from(projection.total).unwrap_or(u64::MAX),
        summaries: projection.summaries,
    }
}
