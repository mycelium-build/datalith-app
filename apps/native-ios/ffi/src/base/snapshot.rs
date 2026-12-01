//! Ported from `crates/datalith-ui/src/viewers/base/snapshot.rs`.
//! Snapshot model and query pipeline for the Base viewer.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use datalith_core::base::{BaseDefinition, DisplayProperty, HARD_RESULT_LIMIT, Summary, ViewType};
use datalith_core::filter::PropertyPath;
use datalith_vault::{BaseDocument, BaseQuery, SummaryRef, VaultCatalog};

use super::BaseSummary;
use super::cells::format_scalar_text;
use super::image;

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
#[derive(Clone, Debug)]
pub(super) struct BaseRow {
    pub(super) path: PathBuf,
    /// Values aligned with `Projection::indices` sources.
    pub(super) values: Vec<serde_json::Value>,
    pub(super) links: Vec<String>,
    /// Class membership aligned with the view's classes, in order.
    pub(super) class_hits: Vec<bool>,
    pub(super) image: Option<String>,
    /// Catalog group label before restoring the YAML scalar type (SQLite groups bools as 0/1).
    pub(super) group_label: Option<String>,
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) struct Projection {
    pub(super) rows: Vec<BaseRow>,
    pub(super) indices: HashMap<String, usize>,
    pub(super) summaries: Vec<BaseSummary>,
    pub(super) group_summaries: HashMap<String, Vec<BaseSummary>>,
    pub(super) total: usize,
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
impl Projection {
    pub(super) fn value<'a>(&self, row: &'a BaseRow, source: &str) -> &'a serde_json::Value {
        self.indices
            .get(source)
            .and_then(|index| row.values.get(*index))
            .unwrap_or(&serde_json::Value::Null)
    }
}

/// Collects every property source the view needs projected; this list is the
/// single source of truth shared by the query and the row values. Graph views
/// project nothing: labels come from paths and class membership from columns.
// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) fn collect_projection_sources(view: &datalith_core::base::BaseView) -> Vec<String> {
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
// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) fn resolve_view_summaries(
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
// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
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

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) fn snapshot_group_key_label(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => "Empty".to_string(),
        Some(value) => match format_scalar_text(value) {
            text if text.trim().is_empty() => "Empty".to_string(),
            text => text,
        },
    }
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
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
        group_label: None,
    }
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) fn path_text(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
pub(super) fn file_name(path: &std::path::Path) -> Option<&str> {
    path.file_stem().and_then(|value| value.to_str())
}
// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
#[allow(clippy::too_many_lines)]
pub(super) async fn load_snapshot(
    definition: &BaseDefinition,
    view: &datalith_core::base::BaseView,
    catalog: &VaultCatalog,
) -> anyhow::Result<Projection> {
    let mut projections = collect_projection_sources(view);
    // SQLite json_extract returns 0/1 for YAML booleans and cannot distinguish
    // JSON-looking strings from containers. Recover note property types from
    // the same catalog transaction, without opening every note individually.
    let note_paths: Vec<_> = projections
        .iter()
        .enumerate()
        .filter_map(
            |(i, source)| match datalith_core::filter::parse_property(source).ok()? {
                PropertyPath::Note(parts) => Some((i, parts)),
                _ => None,
            },
        )
        .collect();
    if !note_paths.is_empty() && !projections.iter().any(|s| s == "file.properties") {
        projections.push("file.properties".into());
    }
    let summaries = resolve_view_summaries(definition, view)?;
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

    let group_index = view
        .group_by
        .as_ref()
        .and_then(|rule| projection_index.get(&rule.property.source));
    let metadata_index = projection_index.get("file.properties");
    for row in &mut rows {
        row.group_label = group_index.map(|i| snapshot_group_key_label(row.values.get(*i)));
        if let Some(metadata) = metadata_index {
            restore_note_types(row, *metadata, &note_paths);
        }
    }

    let image_property = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .or_else(|| view.as_kanban().and_then(|kanban| kanban.image.as_ref()));
    if matches!(view.view_type, ViewType::Cards | ViewType::Kanban)
        && let Some(image) = image_property
    {
        let pending = image::collect_card_image_targets(&image.source, &rows, &projection_index);
        let resolved = if pending.is_empty() {
            BTreeMap::new()
        } else {
            catalog.resolve_paths(pending)
        };
        for row in &mut rows {
            row.image =
                image::resolve_card_image(&image.source, row, &projection_index, &root, &resolved);
        }
    }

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
        .filter_map(|((source, name), value)| summary_display(definition, source, name, value))
        .collect::<Vec<_>>();

    let mut group_summary_map: HashMap<String, Vec<BaseSummary>> = HashMap::new();
    for (key, values) in &selection.summaries {
        let Some(key) = key else { continue };
        let displays = view
            .summaries
            .iter()
            .zip(values.iter())
            .filter_map(|((source, name), value)| summary_display(definition, source, name, value))
            .collect::<Vec<_>>();
        if !displays.is_empty() {
            group_summary_map.insert(snapshot_group_key_label(Some(key)), displays);
        }
    }

    Ok(Projection {
        rows,
        indices: projection_index,
        summaries: summary_labels,
        group_summaries: group_summary_map,
        total: selection.total_matched,
    })
}

fn restore_note_types(row: &mut BaseRow, metadata: usize, note_paths: &[(usize, Vec<String>)]) {
    for (index, parts) in note_paths {
        let raw = row
            .values
            .get(metadata)
            .and_then(|object| parts.iter().try_fold(object, |value, key| value.get(key)))
            .cloned();
        if let Some(raw) = raw
            && let Some(slot) = row.values.get_mut(*index)
        {
            *slot = raw;
        }
    }
}

/// The effective row limit of a view:
/// its explicit limit, or the hard safety ceiling when unset;
/// always clamped to the ceiling.
// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
fn effective_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(HARD_RESULT_LIMIT).min(HARD_RESULT_LIMIT)
}

// Source: crates/datalith-ui/src/viewers/base/snapshot.rs
fn summary_display(
    definition: &BaseDefinition,
    source: &str,
    name: &str,
    value: &serde_json::Value,
) -> Option<BaseSummary> {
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
    Some(BaseSummary {
        source: source.to_string(),
        label,
        title: name.to_string(),
        text: format_scalar_text(value),
    })
}
