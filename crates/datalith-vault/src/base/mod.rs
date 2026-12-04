//! Snapshot model and query pipeline for the Base viewer.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use crate::{BaseDocument, BaseQuery, SummaryRef, VaultCatalog};
use datalith_core::base::{BaseDefinition, DisplayProperty, HARD_RESULT_LIMIT, Summary, ViewType};
use datalith_core::filter::PropertyPath;

mod cells;
mod cover;
pub mod graph;
pub mod kanban;
pub use cells::{
    CellContent, CellLink, cell_content, cell_display_text, cell_editable, editable_source,
    edited_value, frontmatter_key, list_marker, summary_columns, wikilink_parts,
};
pub use cover::CardImage;
mod list;
pub use list::ListItem;

#[derive(Clone, Debug)]
pub struct BaseRow {
    pub path: PathBuf,
    /// Values aligned with `BaseSnapshot::projection_index` sources.
    pub values: Vec<serde_json::Value>,
    pub links: Vec<String>,
    /// Class membership aligned with the view's classes, in order.
    pub class_hits: Vec<bool>,
    pub image: Option<CardImage>,
}

/// One entry of the flattened display sequence: a group header or a row.
#[derive(Clone, Debug)]
pub enum BaseItem {
    Header {
        label: String,
        count: usize,
        ordinal: usize,
    },
    Row {
        index: usize,
        ordinal: usize,
    },
}

#[derive(Clone, Debug)]
pub struct BaseSnapshot {
    pub id: u64, // for caching
    pub definition: BaseDefinition,
    pub view_index: usize,
    pub rows: Vec<BaseRow>,
    /// Shared row/header sequence; list views additionally build `list_items`.
    pub items: Vec<BaseItem>,
    /// List-view display sequence: rows and headers interleaved with Summary pseudo-rows.
    pub list_items: Vec<list::ListItem>,
    pub projection_index: HashMap<String, usize>,
    /// Rendered summary values aligned with the view's `summaries` mapping.
    pub summaries: Vec<SummaryDisplay>,
    /// Per-group summaries keyed by the group label, mirroring `summaries`.
    pub group_summaries: HashMap<String, Vec<SummaryDisplay>>,
    pub total: usize,
    pub omitted: usize,
}

#[derive(Clone, Debug)]
pub struct SummaryDisplay {
    pub source: String,
    pub label: String,
    pub title: String,
    pub text: String,
}

impl BaseSnapshot {
    #[must_use]
    pub fn summary_for(&self, source: &str) -> Option<&SummaryDisplay> {
        self.summaries
            .iter()
            .find(|display| display.source == source)
    }

    /// Summaries for a group header, by its label; empty when ungrouped.
    #[must_use]
    pub fn group_summaries_for(&self, label: &str) -> &[SummaryDisplay] {
        match self.group_summaries.get(label) {
            Some(entries) => entries,
            None => &[],
        }
    }
}

/// One "Pages Sum: 350" entry line for a summary display.
#[must_use]
pub fn summary_entry_text(display: &SummaryDisplay) -> String {
    format!("{} {}: {}", display.label, display.title, display.text)
}

/// Entries joined inline with " · ", or `None` when there are no entries.
#[must_use]
pub fn summary_inline_line(summaries: &[SummaryDisplay]) -> Option<String> {
    if summaries.is_empty() {
        return None;
    }
    Some(
        summaries
            .iter()
            .map(summary_entry_text)
            .collect::<Vec<_>>()
            .join(" · "),
    )
}
impl BaseSnapshot {
    #[must_use]
    pub fn projection_value<'a>(
        &'a self,
        row: &'a BaseRow,
        source: &str,
    ) -> Option<&'a serde_json::Value> {
        let index = self.projection_index.get(source)?;
        row.values.get(*index)
    }
}

/// Collects every property source the view needs projected; this list is the
/// single source of truth shared by the query and the row values. Graph views
/// project nothing: labels come from paths and class membership from columns.
fn collect_projection_sources(view: &datalith_core::base::BaseView) -> Vec<String> {
    if view.view_type == ViewType::Graph {
        return Vec::new();
    }
    let mut sources: Vec<String> = view.order.iter().map(|p| p.source.clone()).collect();
    let image_source = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .or_else(|| view.as_kanban().and_then(|kanban| kanban.image.as_ref()));
    if let Some(image) = image_source
        && !sources.contains(&image.source)
    {
        sources.push(image.source.clone());
    }
    for rule in &view.sort {
        if !sources.contains(&rule.source) {
            sources.push(rule.source.clone());
        }
    }
    if let Some(group) = &view.group_by
        && !sources.contains(&group.property.source)
    {
        sources.push(group.property.source.clone());
    }
    for source in view.summaries.keys() {
        if !sources.contains(source) {
            sources.push(source.clone());
        }
    }
    sources
}

/// Resolves each view summary entry to a default or custom summary reference.
fn resolve_view_summaries(
    definition: &BaseDefinition,
    view: &datalith_core::base::BaseView,
) -> anyhow::Result<Vec<(String, SummaryRef)>> {
    view.summaries
        .iter()
        .map(|(source, name)| {
            Ok((
                source.clone(),
                resolve_summary_reference(definition, source, name)?,
            ))
        })
        .collect()
}

/// Resolves a view summary entry, selecting the date form of `Range` for
/// date-typed sources (`file.mtime`/`file.ctime`).
fn resolve_summary_reference(
    definition: &BaseDefinition,
    source: &str,
    name: &str,
) -> anyhow::Result<SummaryRef> {
    if name == "Range"
        && matches!(
            datalith_core::filter::parse_property(source),
            Ok(PropertyPath::File(
                datalith_core::expr::FileField::Mtime | datalith_core::expr::FileField::Ctime,
            ))
        )
    {
        return Ok(SummaryRef::Default(Summary::DateRange));
    }
    definition
        .resolve_summary_ref(name)
        .ok_or_else(|| anyhow::anyhow!("unknown summary {name:?}"))
}

/// Flattens rows into the display sequence, inserting a header whenever the
/// group key changes; headers do not consume the row limit.
fn build_group_items(
    rows: &[BaseRow],
    projection_index: &HashMap<String, usize>,
    group_source: Option<&String>,
) -> Vec<BaseItem> {
    let Some(group_source) = group_source else {
        return rows
            .iter()
            .enumerate()
            .map(|(index, _)| BaseItem::Row {
                index,
                ordinal: index,
            })
            .collect();
    };
    let group_position = projection_index.get(group_source).copied();
    let mut items = Vec::new();
    let mut current: Option<String> = None;
    let mut header_position: Option<usize> = None;
    let mut header_ordinal = 0usize;
    let mut count = 0usize;
    for (index, row) in rows.iter().enumerate() {
        let label = group_position
            .and_then(|position| row.values.get(position))
            .map_or_else(
                || "Empty".to_string(),
                |value| snapshot_group_key_label(Some(value)),
            );
        if current.as_ref() != Some(&label) {
            current = Some(label.clone());
            items.push(BaseItem::Header {
                label,
                count: 0,
                ordinal: header_ordinal,
            });
            header_ordinal = header_ordinal.saturating_add(1);
            header_position = Some(items.len().saturating_sub(1));
            count = 0;
        }
        items.push(BaseItem::Row {
            index,
            ordinal: count,
        });
        count = count.saturating_add(1);
        if let Some(position) = header_position
            && let Some(BaseItem::Header {
                count: header_count,
                ..
            }) = items.get_mut(position)
        {
            *header_count = count;
        }
    }
    items
}

fn snapshot_group_key_label(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => "Empty".to_string(),
        Some(value) => match format_scalar_text(value) {
            text if text.trim().is_empty() => "Empty".to_string(),
            text => text,
        },
    }
}

fn base_row(document: BaseDocument, root: &std::path::Path) -> BaseRow {
    let path = document
        .path
        .strip_prefix(root)
        .map_or_else(|_| document.path.clone(), std::path::Path::to_path_buf);
    let links = document
        .links
        .iter()
        .filter_map(|link| link.strip_prefix(root).ok().map(path_text))
        .collect();
    BaseRow {
        path,
        values: document.values,
        links,
        class_hits: document.class_hits,
        image: None,
    }
}

#[must_use]
pub fn path_text(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[must_use]
pub fn file_name(path: &std::path::Path) -> Option<&str> {
    path.file_stem().and_then(|value| value.to_str())
}
#[allow(clippy::too_many_lines)]
/// Loads the selected view and its projected values from the vault catalog.
///
/// # Errors
/// Returns the query error when the view cannot be evaluated.
pub async fn load_snapshot(
    definition: BaseDefinition,
    selected_name: Option<&str>,
    catalog: VaultCatalog,
    extra_projections: &[&str],
) -> anyhow::Result<BaseSnapshot> {
    let view_index = selected_name
        .and_then(|name| definition.views.iter().position(|view| view.name == name))
        .unwrap_or_default();
    let view = definition
        .views
        .get(view_index)
        .ok_or_else(|| anyhow::anyhow!("Base view is missing"))?;

    let mut projections = collect_projection_sources(view);
    for &source in extra_projections {
        if !projections.iter().any(|entry| entry == source) {
            projections.push(source.to_owned());
        }
    }
    let summaries = resolve_view_summaries(&definition, view)?;
    let classes = view.as_graph().map_or_else(Vec::new, |config| {
        config
            .classes
            .iter()
            .map(|class| class.filters.clone())
            .collect()
    });
    let selection = catalog
        .query_base(BaseQuery {
            filters: definition.combined_filters(view),
            formulas: definition.formulas.clone(),
            projections: projections.clone(),
            sort: view
                .sort
                .iter()
                .map(|rule| (rule.source.clone(), rule.direction))
                .collect(),
            group_by: view
                .group_by
                .as_ref()
                .map(|group| (group.property.source.clone(), group.direction)),
            summaries,
            classes,
            limit: Some(effective_limit(view.limit)),
        })
        .await?;

    let root = catalog.root();
    let mut rows = selection
        .documents
        .into_iter()
        .map(|document| base_row(document, &root))
        .collect::<Vec<_>>();

    let mut projection_index = HashMap::new();
    for (index, source) in projections.iter().enumerate() {
        projection_index.insert(source.clone(), index);
    }

    let image_property = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .or_else(|| view.as_kanban().and_then(|kanban| kanban.image.as_ref()));
    if matches!(view.view_type, ViewType::Cards | ViewType::Kanban)
        && let Some(image) = image_property
    {
        let pending = cover::collect_card_image_targets(&image.source, &rows, &projection_index);
        let resolved = if pending.is_empty() {
            BTreeMap::new()
        } else {
            catalog.resolve_paths(pending)
        };
        for row in &mut rows {
            row.image =
                cover::resolve_card_image(&image.source, row, &projection_index, &root, &resolved);
        }
    }

    let group_source = view
        .group_by
        .as_ref()
        .map(|group| group.property.source.clone());
    let items = build_group_items(&rows, &projection_index, group_source.as_ref());

    // The None-keyed entry aggregates the whole set (footer); Some-keyed ones are groups.
    let whole_set = selection
        .summaries
        .iter()
        .find(|(key, _)| key.is_none())
        .map(|(_, values)| values);
    let summary_labels = view
        .summaries
        .iter()
        .zip(whole_set.into_iter().flatten())
        .filter_map(|((source, name), value)| summary_display(&definition, source, name, value))
        .collect::<Vec<_>>();

    let mut group_summary_map: HashMap<String, Vec<SummaryDisplay>> = HashMap::new();
    for (key, values) in &selection.summaries {
        let Some(key) = key else { continue };
        let displays = view
            .summaries
            .iter()
            .zip(values.iter())
            .filter_map(|((source, name), value)| summary_display(&definition, source, name, value))
            .collect::<Vec<_>>();
        if !displays.is_empty() {
            group_summary_map.insert(snapshot_group_key_label(Some(key)), displays);
        }
    }

    // Summary pseudo-rows exist only for list views; other views render summaries themselves.
    let list_items = if view.view_type == ViewType::List {
        list::list_items(
            &items,
            &summary_labels,
            &group_summary_map,
            view.group_by.is_some(),
        )
    } else {
        Vec::new()
    };

    let rows_len = rows.len();
    Ok(BaseSnapshot {
        id: 0,
        definition,
        view_index,
        projection_index,
        items,
        list_items,
        summaries: summary_labels,
        group_summaries: group_summary_map,
        rows,
        total: selection.total_matched,
        omitted: selection.total_matched.saturating_sub(rows_len),
    })
}

/// The effective row limit of a view:
/// its explicit limit, or the hard safety ceiling when unset;
/// always clamped to the ceiling.
fn effective_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(HARD_RESULT_LIMIT).min(HARD_RESULT_LIMIT)
}

fn summary_display(
    definition: &BaseDefinition,
    source: &str,
    name: &str,
    value: &serde_json::Value,
) -> Option<SummaryDisplay> {
    if value.is_null() {
        return None;
    }
    let path = datalith_core::filter::parse_property(source).ok()?;
    let label = definition
        .display_label(&DisplayProperty {
            source: source.to_string(),
            path,
        })
        .to_string();
    Some(SummaryDisplay {
        source: source.to_string(),
        label,
        title: name.to_string(),
        text: format_scalar_text(value),
    })
}

#[must_use]
pub fn format_scalar_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(number) => format_number_text(number),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(values) => values
            .iter()
            .map(format_scalar_text)
            .collect::<Vec<_>>()
            .join(", "),
        serde_json::Value::Object(_) => yaml_serde::to_string(value)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

fn format_number_text(number: &serde_json::Number) -> String {
    number
        .as_i64()
        .map(|value| value.to_string())
        .or_else(|| {
            number.as_f64().map(|value| {
                let rounded = (value * 1000.0).round() / 1000.0;
                if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
                    format!("{rounded:.0}")
                } else {
                    format!("{rounded}")
                }
            })
        })
        .unwrap_or_default()
}
