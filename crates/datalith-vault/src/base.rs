//! Snapshot model and query pipeline for the Base viewer.

pub mod sections;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::{BaseDocument, BaseQuery, SummaryRef, VaultCatalog};
use datalith_core::base::{
    BaseDefinition, BaseView, DisplayProperty, HARD_RESULT_LIMIT, Summary, ViewType,
};
use datalith_core::filter::PropertyPath;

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
    pub list_items: Vec<ListItem>,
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
pub(crate) fn collect_projection_sources(view: &BaseView) -> Vec<String> {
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
    view: &BaseView,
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

/// Run a parsed view against the catalog. Resolve images with the platform's file access.
/// # Errors
/// Returns the query error or a missing view.
pub async fn load_snapshot(
    definition: BaseDefinition,
    selected_name: Option<&str>,
    catalog: &VaultCatalog,
) -> anyhow::Result<BaseSnapshot> {
    snapshot(definition, selected_name, catalog, None).await
}

/// Run on a background worker. Keep the original note types for editing in
/// the same transaction, since SQLite projects booleans as integers.
/// # Errors
/// Returns selection errors or cancellation.
pub fn editable_snapshot(
    definition: BaseDefinition,
    selected_name: Option<&str>,
    catalog: &VaultCatalog,
    cancelled: &AtomicBool,
) -> anyhow::Result<BaseSnapshot> {
    pollster::block_on(snapshot(
        definition,
        selected_name,
        catalog,
        Some(cancelled),
    ))
}

#[allow(clippy::too_many_lines)]
async fn snapshot(
    definition: BaseDefinition,
    selected_name: Option<&str>,
    catalog: &VaultCatalog,
    cancelled: Option<&AtomicBool>,
) -> anyhow::Result<BaseSnapshot> {
    let view_index = selected_name
        .and_then(|name| definition.views.iter().position(|view| view.name == name))
        .unwrap_or_default();
    let view = definition
        .views
        .get(view_index)
        .ok_or_else(|| anyhow::anyhow!("Base view is missing"))?;

    let mut projections = collect_projection_sources(view);
    if cancelled.is_some() && !projections.iter().any(|key| key == "file.properties") {
        projections.push("file.properties".into());
    }
    let summaries = resolve_view_summaries(&definition, view)?;
    let classes = view.as_graph().map_or_else(Vec::new, |config| {
        config
            .classes
            .iter()
            .map(|class| class.filters.clone())
            .collect()
    });
    let query = BaseQuery {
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
    };
    let selection = if let Some(flag) = cancelled {
        catalog.query_on_worker(query, flag).await?
    } else {
        catalog.query_base(query).await?
    };

    let root = catalog.root();
    let rows = selection
        .documents
        .into_iter()
        .map(|document| base_row(document, &root))
        .collect::<Vec<_>>();

    let mut projection_index = HashMap::new();
    for (index, source) in projections.iter().enumerate() {
        projection_index.insert(source.clone(), index);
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
        list_items(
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
/// One line of the list view: a group header, a row, or a Summary pseudo-row.
#[derive(Clone, Debug)]
pub enum ListItem {
    Header { label: String, ordinal: usize },
    Row { index: usize, ordinal: usize },
    Summary { group: Option<String> },
}

fn list_items(
    items: &[BaseItem],
    whole_set: &[SummaryDisplay],
    group_summaries: &HashMap<String, Vec<SummaryDisplay>>,
    grouped: bool,
) -> Vec<ListItem> {
    let mut result = Vec::with_capacity(items.len());
    if !grouped && !whole_set.is_empty() {
        result.push(ListItem::Summary { group: None });
    }
    for item in items {
        match item {
            BaseItem::Header { label, ordinal, .. } => {
                let has_entries = group_summaries
                    .get(label)
                    .is_some_and(|entries| !entries.is_empty());
                result.push(ListItem::Header {
                    label: label.clone(),
                    ordinal: *ordinal,
                });
                if has_entries {
                    result.push(ListItem::Summary {
                        group: Some(label.clone()),
                    });
                }
            }
            BaseItem::Row { index, ordinal } => result.push(ListItem::Row {
                index: *index,
                ordinal: *ordinal,
            }),
        }
    }
    result
}

pub struct Column {
    pub label: String,
    pub count: usize,
    pub ordinal: usize,
    pub rows: Vec<usize>,
    /// Typed group value used when creating or moving cards.
    pub raw: serde_json::Value,
}

#[must_use]
pub fn build_columns(snapshot: &BaseSnapshot, view: &BaseView) -> Vec<Column> {
    let group_source = view
        .as_kanban()
        .map_or_default(|config| config.group.property.source.clone());
    let mut columns: Vec<Column> = Vec::new();
    for item in &snapshot.items {
        match item {
            BaseItem::Header {
                label,
                count,
                ordinal,
                ..
            } => {
                columns.push(Column {
                    label: label.clone(),
                    count: *count,
                    ordinal: *ordinal,
                    rows: Vec::new(),
                    raw: serde_json::Value::Null,
                });
            }
            BaseItem::Row { index, .. } => {
                if let Some(column) = columns.last_mut() {
                    column.rows.push(*index);
                }
            }
        }
    }
    // Each column's raw group value comes from its own first row.
    for column in &mut columns {
        let Some(row) = column
            .rows
            .first()
            .and_then(|index| snapshot.rows.get(*index))
        else {
            continue;
        };
        let value = snapshot.projection_value(row, &group_source);
        column.raw = value.cloned().unwrap_or_default();
    }
    columns
}

#[must_use]
pub fn is_folder_group(view: &BaseView) -> bool {
    view.as_kanban()
        .is_some_and(|config| config.group.property.source == "file.folder")
}

#[derive(Clone, Debug)]
pub enum CardImage {
    Local(std::path::PathBuf),
    External(String),
}

#[must_use]
pub fn normalize_card_image_target(value: &str) -> String {
    let value = value.trim();
    let value = value
        .strip_prefix("![[")
        .and_then(|value| value.strip_suffix("]]"))
        .or_else(|| {
            value
                .strip_prefix("[[")
                .and_then(|value| value.strip_suffix("]]"))
        })
        .unwrap_or(value);
    let value = value
        .split_once("](")
        .map_or(value, |(_, value)| value.strip_suffix(')').unwrap_or(value));
    value
        .split_once('|')
        .map_or(value, |(target, _)| target)
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_string()
}
#[must_use]
pub fn cell_display_text(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
) -> String {
    if property.source == "file.name" {
        return file_name(&row.path).unwrap_or_default().to_string();
    }
    snapshot
        .projection_value(row, &property.source)
        .map_or_default(format_scalar_text)
}

/// Splits `[[target|label]]`-shaped string values into interactive parts.
#[must_use]
pub fn wikilink_parts(value: &serde_json::Value) -> Option<(String, String)> {
    let raw = value.as_str()?;
    let inner = raw.strip_prefix("[[")?.strip_suffix("]]")?;
    let (target, label) = inner.split_once('|').unwrap_or((inner, inner));
    Some((label.to_string(), target.to_string()))
}

/// Renders a scalar the way the compatibility matrix documents: lists as
/// comma-separated values, objects as compact YAML, nulls as empty cells.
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

#[must_use]
pub fn editable_source(source: &str, has_frontmatter: bool) -> bool {
    if source.starts_with("file.") || source.starts_with("formula.") {
        return false;
    }
    has_frontmatter
}

/// Parse input using the type of the original cell.
/// # Errors
/// Rejects invalid numbers, booleans and structured values.
pub fn edited_value(
    original: Option<&serde_json::Value>,
    text: &str,
) -> anyhow::Result<Option<serde_json::Value>> {
    use serde_json::Value;
    if text.is_empty() {
        return Ok(None);
    }
    let value = match original {
        Some(Value::Number(_)) => Value::Number(
            text.trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Enter a valid number"))?,
        ),
        Some(Value::Bool(_)) => Value::Bool(
            text.trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Enter true or false"))?,
        ),
        Some(Value::Array(_) | Value::Object(_)) => {
            anyhow::bail!("This property requires a structured value")
        }
        _ => Value::String(text.to_owned()),
    };
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn grouped_list_counts_only_rows_and_inserts_each_summary_once() {
        let rows = [json!(null), json!("A"), json!("A")]
            .into_iter()
            .map(|value| BaseRow {
                path: PathBuf::new(),
                values: vec![value],
                links: vec![],
                class_hits: vec![],
                image: None,
            })
            .collect::<Vec<_>>();
        let key = "status".to_owned();
        let items = build_group_items(&rows, &HashMap::from([(key.clone(), 0)]), Some(&key));
        let summary = SummaryDisplay {
            source: key,
            label: "Status".into(),
            title: "Filled".into(),
            text: "2".into(),
        };
        let groups = HashMap::from([("A".into(), vec![summary])]);
        assert!(matches!(items.as_slice(), [
            BaseItem::Header {count:1,label,..},BaseItem::Row{index:0,..},
            BaseItem::Header{count:2,..},BaseItem::Row{index:1,ordinal:0},
            BaseItem::Row{index:2,ordinal:1}] if label=="Empty"));
        assert!(matches!(list_items(&items,&[],&groups,true).as_slice(),[
            ListItem::Header{..},ListItem::Row{..},ListItem::Header{..},
            ListItem::Summary{group:Some(label)},ListItem::Row{..},ListItem::Row{..}
        ] if label=="A"));
    }

    fn desktop_notes() -> PathBuf {
        use std::fs;
        let root = std::env::temp_dir().join(format!("base-desktop-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (name, body) in [
            (
                "A",
                "status: open\nrating: 4\nday: 2020-03-05\nref: \"[[B|alias]]\"\nmix: true",
            ),
            (
                "B",
                "status: open\nrating: 2\nday: 2021-08-03\nmix: [hi, there]",
            ),
            ("C", "status: closed\nrating: 3\nmix: 1.234567"),
            ("D", "mix: \"\""),
            ("E", "mix: null"),
            ("F", "mix: {key: true}"),
            ("G", ""),
        ] {
            let link = if name == "A" { "[[B]]" } else { "" };
            fs::write(
                root.join(format!("{name}.md")),
                format!("---\n{body}\n---\n{link}"),
            )
            .unwrap();
        }
        root
    }

    // Expected values captured from the pre-extraction desktop viewer (22433701).
    #[test]
    fn desktop_snapshot_results() {
        let root = desktop_notes();
        let catalog =
            VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(10));
        let query = |kind: &str, extra: &str| {
            let source = format!(
                r"views:
  - type: {kind}
    name: Case
    order: [file.name, rating, status, mix, day, ref, absent, file.links]
    sort: [{{property: rating, direction: DESC}}, {{property: file.name}}]
    {extra}
"
            );
            pollster::block_on(load_snapshot(
                BaseDefinition::parse(&source).unwrap(),
                None,
                &catalog,
            ))
            .unwrap()
        };
        let list = query(
            "list",
            "groupBy: {property: status}\n    summaries: {rating: Sum}",
        );
        let rendered: Vec<_> = list
            .rows
            .iter()
            .map(|row| {
                list.definition.views[0]
                    .order
                    .iter()
                    .map(|p| cell_display_text(&list, row, p))
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect();
        assert_eq!(
            rendered,
            [
                "C|3|closed|1.235||||",
                "A|4|open|1|2020-03-05|[[B|alias]]||B.md, B.md",
                "B|2|open|hi, there|2021-08-03|||",
                "D|||||||",
                "E|||||||",
                "F|||key: true||||",
                "G|||||||",
            ]
        );
        assert_eq!(list.rows[1].links, ["B.md"]);
        assert_eq!(list.rows[3].values[3], json!(""));
        assert_eq!(list.rows[4].values[3], json!(null));
        assert_eq!(
            summary_inline_line(&list.summaries).as_deref(),
            Some("rating Sum: 9")
        );
        assert_eq!(list.group_summaries_for("open")[0].text, "6");
        assert_eq!(list.group_summaries_for("closed")[0].text, "3");
        assert!(list.group_summaries_for("Empty").is_empty());
        let board = query("kanban", "groupBy: {property: status}");
        let columns = build_columns(&board, &board.definition.views[0]);
        assert_eq!(
            columns
                .into_iter()
                .map(|c| (c.label, c.rows, c.raw))
                .collect::<Vec<_>>(),
            [
                ("closed".into(), vec![0], json!("closed")),
                ("open".into(), vec![1, 2], json!("open")),
                ("Empty".into(), vec![3, 4, 5, 6], json!(null))
            ]
        );
        let limited = query("table", "limit: 2");
        assert_eq!((limited.total, limited.omitted), (7, 5));
        assert_eq!(limited.rows[0].path, PathBuf::from("A.md"));
        assert_eq!(limited.rows[1].path, PathBuf::from("C.md"));
        assert_eq!(
            query("table", "filters: 'day > \"2021-01-01\"'").rows[0].path,
            PathBuf::from("B.md")
        );
        assert!(query("table", "filters: 'rating > 90'").rows.is_empty());
        drop(catalog);
        std::fs::remove_dir_all(root).unwrap();
    }
}
