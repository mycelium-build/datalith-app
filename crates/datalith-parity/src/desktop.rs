//! Values as the desktop computes and shows them, built through the desktop's code paths.
//!
//! Where the desktop glue around a shared function is still private to `apps/desktop` or
//! `datalith-ui`, the few lines it adds are restated here, with the file they come from. Each of
//! those moves into a shared crate in a later milestone (architecture §3.2), and the restatement
//! is replaced by a call.

use std::path::Path;

use anyhow::{Context as _, Result};
use datalith_core::base::{
    BaseDefinition, BaseView, DisplayProperty, GraphColor, ListMarkers, ViewType,
};
use datalith_vault::base::{
    BaseItem, BaseRow, BaseSnapshot, CardImage, SummaryDisplay, file_name, format_scalar_text,
    graph::{self, GraphSnapshot, Simulation, ViewEdgeStyle},
    load_snapshot,
};
use serde_json::{Value, json};

use crate::FixtureVault;
use crate::golden::number;

/// The queries of `search_ranking_matches_desktop`: names and contents, duplicated names,
/// surrogate pairs, a 200 KB note, two words, and one query under the 3-byte minimum.
pub const SEARCH_QUERIES: [&str; 7] = [
    "search",
    "Same Name",
    "lighthouse",
    "harmonica",
    "zeppelin",
    "graph physics",
    " ab ",
];

/// `MIN_SEARCH_QUERY_LENGTH` in `apps/desktop/src/ui/palette.rs`.
const MIN_SEARCH_QUERY_LENGTH: usize = 3;

/// The ranked hits the desktop palette lists for `query` (`Palette::search` in
/// `apps/desktop/src/ui/palette.rs`): the trimmed query, nothing under 3 bytes, otherwise
/// `VaultCatalog::search` as is.
///
/// Hits with equal scores are listed by path: their engine order depends on the order the index
/// was built in, which is not a rule. Highlights are UTF-8 byte ranges of the excerpt.
#[must_use]
pub fn search(vault: &FixtureVault, query: &str) -> Value {
    let query = query.trim();
    let mut hits = if query.len() < MIN_SEARCH_QUERY_LENGTH {
        Vec::new()
    } else {
        vault.catalog.search(query)
    };
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.path.cmp(&b.path))
    });
    Value::Array(
        hits.iter()
            .map(|hit| {
                json!({
                    "path": vault.relative(&hit.path),
                    "name": datalith_vault::path::display_name(&hit.path),
                    "score": number(hit.score),
                    "excerpt": hit.snippet,
                    "highlights": hit
                        .highlights
                        .iter()
                        .map(|range| json!([range.start, range.end]))
                        .collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// [`search`] for every query of [`SEARCH_QUERIES`].
#[must_use]
pub fn search_ranking(vault: &FixtureVault) -> Value {
    Value::Array(
        SEARCH_QUERIES
            .iter()
            .map(|query| json!({ "query": query, "hits": search(vault, query) }))
            .collect(),
    )
}

/// Sources whose values are file times: the fixture copy pins modification times, but creation
/// times and the time zone of their text are the machine's.
const TIME_SOURCES: [&str; 2] = ["file.mtime", "file.ctime"];

/// What a golden holds in place of a file time.
pub const MASKED_TIME: &str = "<time>";

fn masked(source: &str, text: String) -> String {
    if TIME_SOURCES.contains(&source) {
        MASKED_TIME.to_owned()
    } else {
        text
    }
}

/// Loads `view` of the Base at `base` as `BaseViewState::spawn_query` does
/// (`crates/datalith-ui/src/viewers/base/mod.rs`): no extra projection.
///
/// # Errors
/// Returns an error when the Base does not parse or the query fails.
pub fn load_base(vault: &FixtureVault, base: &str, view: &str) -> Result<BaseSnapshot> {
    let source = datalith_vault::source::read_to_string(&vault.root.join(base))?;
    let definition = BaseDefinition::parse(&source)?;
    pollster::block_on(load_snapshot(
        definition,
        Some(view),
        vault.catalog.clone(),
        &[],
    ))
}

fn current_view(snapshot: &BaseSnapshot) -> Result<&BaseView> {
    snapshot
        .definition
        .views
        .get(snapshot.view_index)
        .context("the snapshot has no selected view")
}

const fn layout_name(view: &BaseView) -> &'static str {
    match view.view_type {
        ViewType::Table => "table",
        ViewType::List => "list",
        ViewType::Cards => "cards",
        ViewType::Kanban => "kanban",
        ViewType::Graph => "graph",
    }
}

fn summaries(entries: &[SummaryDisplay]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|summary| {
                json!({
                    "key": summary.source,
                    "label": summary.label,
                    "title": summary.title,
                    "text": masked(&summary.source, summary.text.clone()),
                })
            })
            .collect(),
    )
}

/// `wikilink_parts` in `crates/datalith-ui/src/viewers/base/cells.rs`: the label shown for a
/// `[[target|label]]` value.
fn wikilink_label(value: &Value) -> Option<String> {
    let inner = value.as_str()?.strip_prefix("[[")?.strip_suffix("]]")?;
    Some(
        inner
            .split_once('|')
            .map_or(inner, |(_, label)| label)
            .to_owned(),
    )
}

/// The text of a cell shown without an edit affordance: `render_property_cell` in
/// `crates/datalith-ui/src/viewers/base/cells.rs`. `file.links` shows one link per target,
/// named by its file name; they are joined with ", " here.
fn read_only_text(snapshot: &BaseSnapshot, row: &BaseRow, property: &DisplayProperty) -> String {
    if property.source == "file.name" {
        return file_name(&row.path).unwrap_or_default().to_owned();
    }
    let Some(value) = snapshot.projection_value(row, &property.source) else {
        return String::new();
    };
    if property.source == "file.links" {
        return value
            .as_str()
            .unwrap_or_default()
            .split(", ")
            .map(|target| file_name(Path::new(target)).unwrap_or(target))
            .collect::<Vec<_>>()
            .join(", ");
    }
    wikilink_label(value).unwrap_or_else(|| format_scalar_text(value))
}

/// Whether a table or list cell offers inline editing (`render_editable_cell` and
/// `editable_source` in `crates/datalith-ui/src/viewers/base/cells.rs`).
fn editable(
    vault: &FixtureVault,
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
) -> bool {
    let read_only = datalith_vault::source::is_read_only(&vault.root.join(&row.path));
    let has_frontmatter = vault.catalog.has_yaml_frontmatter(&row.path);
    let source = property.source.as_str();
    !read_only
        && has_frontmatter
        && !source.starts_with("file.")
        && !source.starts_with("formula.")
        && !matches!(
            snapshot.projection_value(row, source),
            Some(Value::Array(_) | Value::Object(_))
        )
}

/// One cell as the desktop shows it: an editable cell shows `cell_display_text` (the raw scalar
/// text), any other cell [`read_only_text`]. Cards never edit.
fn cell(
    vault: &FixtureVault,
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
    cards: bool,
) -> Value {
    let editable = !cards && editable(vault, snapshot, row, property);
    let text = if editable && property.source != "file.name" {
        snapshot
            .projection_value(row, &property.source)
            .map_or_else(String::new, format_scalar_text)
    } else {
        read_only_text(snapshot, row, property)
    };
    json!({ "text": masked(&property.source, text), "editable": editable })
}

/// The list marker of a row (`render_list_row` in `crates/datalith-ui/src/viewers/base/list.rs`).
fn marker(markers: ListMarkers, ordinal: usize) -> String {
    match markers {
        ListMarkers::Bullets => "• ".to_owned(),
        ListMarkers::Numbers => format!("{}. ", ordinal.saturating_add(1)),
        ListMarkers::None => String::new(),
    }
}

/// A table, list or cards view as the desktop shows it: its columns, then groups with their
/// counts, summaries and rows, then the footer summaries.
///
/// Lists add each row's marker and the separator; cards add each row's cover and leave out the
/// cover property, as `render_card` does.
///
/// # Errors
/// Returns an error when the Base cannot be loaded.
pub fn base_view(vault: &FixtureVault, base: &str, view_name: &str) -> Result<Value> {
    let snapshot = load_base(vault, base, view_name)?;
    let view = current_view(&snapshot)?;
    let cards = view.as_cards();
    let image_source = cards
        .and_then(|cards| cards.image.as_ref())
        .map(|image| image.source.as_str());
    let order: Vec<&DisplayProperty> = view
        .order
        .iter()
        .filter(|property| image_source != Some(property.source.as_str()))
        .collect();
    let list = view.as_list();
    let mut groups: Vec<Value> = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut header: Option<(String, usize)> = None;
    let flush = |groups: &mut Vec<Value>, header: Option<(String, usize)>, rows: Vec<Value>| {
        let (heading, count, summary) = header.map_or_else(
            || (Value::Null, rows.len(), json!([])),
            |(label, count)| {
                let summary = summaries(snapshot.group_summaries_for(&label));
                (Value::String(label), count, summary)
            },
        );
        groups.push(
            json!({ "heading": heading, "count": count, "summaries": summary, "rows": rows }),
        );
    };
    for item in &snapshot.items {
        match item {
            BaseItem::Header { label, count, .. } => {
                if header.is_some() || !rows.is_empty() {
                    flush(&mut groups, header.take(), std::mem::take(&mut rows));
                }
                header = Some((label.clone(), *count));
            }
            BaseItem::Row { index, ordinal } => {
                let row = snapshot.rows.get(*index).context("row out of range")?;
                let mut value = json!({
                    "path": datalith_vault::base::path_text(&row.path),
                    "cells": order
                        .iter()
                        .map(|property| cell(vault, &snapshot, row, property, cards.is_some()))
                        .collect::<Vec<_>>(),
                });
                if let (Some(list), Some(object)) = (list, value.as_object_mut()) {
                    object.insert("marker".into(), marker(list.markers, *ordinal).into());
                }
                if let (Some(_), Some(object)) = (cards, value.as_object_mut()) {
                    let cover = row.image.as_ref().map(|image| match image {
                        CardImage::Local(path) => vault.relative(path),
                        CardImage::External(url) => url.clone(),
                    });
                    object.insert("cover".into(), cover.into());
                }
                rows.push(value);
            }
        }
    }
    if header.is_some() || !rows.is_empty() {
        flush(&mut groups, header, rows);
    }
    let mut value = json!({
        "base": base,
        "view": view_name,
        "layout": layout_name(view),
        "columns": order
            .iter()
            .map(|property| json!({
                "key": property.source,
                "label": snapshot.definition.display_label(property),
            }))
            .collect::<Vec<_>>(),
        "groups": groups,
        "footer": summaries(&snapshot.summaries),
    });
    if let (Some(list), Some(object)) = (list, value.as_object_mut()) {
        object.insert("separators".into(), list.separators.clone().into());
        object.insert("indent_properties".into(), list.indent_properties.into());
    }
    Ok(value)
}

/// The Base views of `base_table_matches_desktop`.
pub const BASE_TABLES: [(&str, &str); 2] = [
    ("examples/bases/Library.base", "Library by status"),
    ("Overview.base", "Notes"),
];

/// The Base views of `base_list_and_cards_match_desktop`.
pub const BASE_LISTS_AND_CARDS: [(&str, &str); 2] = [
    ("examples/bases/Library.base", "Recently touched"),
    ("examples/bases/Library.base", "Covers"),
];

/// [`base_view`] for each of `views`.
///
/// # Errors
/// Returns the first view that cannot be loaded.
pub fn base_views(vault: &FixtureVault, views: &[(&str, &str)]) -> Result<Value> {
    views
        .iter()
        .map(|(base, view)| base_view(vault, base, view))
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

/// The graph of a Base view, with the class of each node.
///
/// It is built as `BaseViewState::update_graph` builds it
/// (`crates/datalith-ui/src/viewers/base/mod.rs`): `graph::build` over the view's snapshot. A
/// node's class is the first class whose filter it matches.
///
/// The desktop passes the vault root, and `graph::build` seeds each node's start position with a
/// hash of its absolute path, so the same vault starts from a different layout in every folder.
/// The goldens pass an empty root instead: node keys and start positions then depend on the
/// vault-relative path only, which is the same on every machine and in every app. Until the
/// desktop does the same, its layout matches these goldens for no real folder; see
/// [`GRAPH_ROOT`].
///
/// # Errors
/// Returns an error when the Base cannot be loaded or the view is not a graph.
pub fn graph(
    vault: &FixtureVault,
    base: &str,
    view: &str,
) -> Result<(GraphSnapshot, Vec<Option<String>>)> {
    let snapshot = load_base(vault, base, view)?;
    let config = current_view(&snapshot)?
        .as_graph()
        .context("the view is not a graph")?;
    let built = graph::build(config, Path::new(GRAPH_ROOT), &snapshot);
    let classes = built
        .nodes
        .iter()
        .map(|node| {
            let row = snapshot
                .rows
                .iter()
                .find(|row| Path::new(GRAPH_ROOT).join(&row.path) == node.path)?;
            let index = row.class_hits.iter().position(|hit| *hit)?;
            config.classes.get(index).map(|class| class.name.clone())
        })
        .collect();
    Ok((built, classes))
}

/// The root the graph goldens are built with: none, so nodes are keyed by vault-relative paths.
pub const GRAPH_ROOT: &str = "";

fn color(color: Option<GraphColor>) -> Value {
    color.map_or(Value::Null, |c| {
        json!([
            number(c.red),
            number(c.green),
            number(c.blue),
            number(c.alpha)
        ])
    })
}

fn edge_style(style: ViewEdgeStyle) -> Value {
    json!({ "color": color(style.color), "width": number(style.width) })
}

/// The Base graph views of the parity goldens: the sample's wiki graph and the 120-node fixture.
pub const GRAPHS: [(&str, &str); 2] = [
    ("Overview.base", "Wiki"),
    ("parity/graph/Graph.base", "Network"),
];

/// The graph model of a Base view: nodes with their styles, radii, classes and starting
/// positions, edges, legend, forces, edge styles and summaries.
///
/// # Errors
/// Returns an error when the graph cannot be built.
pub fn graph_model(vault: &FixtureVault, base: &str, view: &str) -> Result<Value> {
    let (built, classes) = graph(vault, base, view)?;
    let nodes = built
        .nodes
        .iter()
        .zip(classes)
        .map(|(node, class)| {
            json!({
                "path": vault.relative(&node.path),
                "label": node.label,
                "class": class,
                "orphan": node.orphan,
                "color": color(node.color),
                "border_color": color(node.border_color),
                "border_width": number(node.border_width),
                "hover_color": color(node.hover_color),
                "hover_size": number(node.hover_size),
                "hover_border_color": color(node.hover_border_color),
                "hover_border_width": number(node.hover_border_width),
                "radius": number(node.radius),
                "center_weight": number(node.center_weight),
                "position": [number(node.position.x), number(node.position.y)],
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "base": base,
        "view": view,
        "nodes": nodes,
        "edges": built
            .edges
            .iter()
            .map(|edge| json!([edge.source, edge.target, edge.reciprocal]))
            .collect::<Vec<_>>(),
        "legend": built
            .legend
            .iter()
            .map(|entry| json!({ "name": entry.name, "color": color(entry.color) }))
            .collect::<Vec<_>>(),
        "physics": {
            "center_strength": number(built.physics.center.strength),
            "repulsion_strength": number(built.physics.repulsion.strength),
            "link_strength": number(built.physics.link.strength),
            "link_distance": number(built.physics.link.distance),
        },
        "edge": { "color": color(built.edge_color), "width": number(built.edge_width) },
        "edge_hover_outgoing": edge_style(built.edge_hover_outgoing),
        "edge_hover_incoming": edge_style(built.edge_hover_incoming),
        "edge_hover_both": edge_style(built.edge_hover_both),
        "arrow": built.arrow,
        "summaries": built.summaries,
    }))
}

/// Simulation steps of `graph_layout_matches_desktop`.
pub const LAYOUT_STEPS: usize = 300;

/// Node positions after [`LAYOUT_STEPS`] frames of an untouched graph.
///
/// The layout starts from the deterministic start of [`graph`]; the desktop steps `Simulation::default()` once per frame with no pinned node
/// (`GraphState::render_canvas` in `crates/datalith-ui/src/viewers/base/graph/mod.rs`).
///
/// # Errors
/// Returns an error when the graph cannot be built.
pub fn graph_layout(vault: &FixtureVault, base: &str, view: &str) -> Result<Value> {
    let (mut built, _) = graph(vault, base, view)?;
    let mut simulation = Simulation::default();
    for _ in 0..LAYOUT_STEPS {
        simulation.step(&mut built, None);
    }
    Ok(json!({
        "base": base,
        "view": view,
        "steps": LAYOUT_STEPS,
        "sleeping": simulation.is_sleeping(),
        "positions": built
            .nodes
            .iter()
            .map(|node| json!([vault.relative(&node.path), number(node.position.x), number(node.position.y)]))
            .collect::<Vec<_>>(),
    }))
}
