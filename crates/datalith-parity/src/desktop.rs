//! Values as the desktop computes and shows them, built through the desktop's code paths.
//!
//! What the desktop shows is computed by `datalith_vault` (cell text, edit rule, list markers,
//! summary columns, graph model and physics); this module only walks it in the order the
//! desktop draws it. The few lines of glue still private to `apps/desktop` or `datalith-ui` are
//! named with the file they come from.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use datalith_core::base::{BaseDefinition, BaseView, DisplayProperty, GraphColor, ViewType};
use datalith_vault::base::{
    BaseItem, BaseRow, BaseSnapshot, CardImage, SummaryDisplay, cell_content, cell_display_text,
    cell_editable,
    graph::{self, GraphSnapshot, Simulation, ViewEdgeStyle},
    list_marker, load_snapshot, summary_columns,
};
use datalith_vault::search::presentation::{self, Hint, ScoreTier};
use datalith_vault::source::provider::{Attributes, DocumentProvider, Mount};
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

/// The ranked hits the desktop palette lists for `query`.
///
/// As `Palette::search` in `apps/desktop/src/ui/palette.rs`: the trimmed query, nothing under 3
/// bytes, otherwise `VaultCatalog::search` in the order it returns. Highlights are UTF-8 byte ranges of the excerpt.
#[must_use]
pub fn search(vault: &FixtureVault, query: &str) -> Value {
    let mut hits =
        presentation::searchable(query).map_or_default(|query| vault.catalog.search(query));
    sort_ties_by_path(&mut hits, |hit| hit.score, |hit| hit.path.clone());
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

/// Lists each run of consecutive hits with equal scores by path, and leaves everything else in
/// the order the engine returned.
///
/// The engine breaks score ties by the order the index was built in, which is not a rule; the
/// ranking itself is, so it is never re-sorted.
pub fn sort_ties_by_path<T, K: Ord>(
    hits: &mut [T],
    score: impl Fn(&T) -> f32,
    path: impl Fn(&T) -> K,
) {
    let mut start = 0;
    while start < hits.len() {
        let first = hits.get(start).map(&score);
        let run = hits
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(|hit| Some(score(hit)) == first)
            .count()
            .max(1);
        if let Some(group) = hits.get_mut(start..start.saturating_add(run)) {
            group.sort_by_key(&path);
        }
        start = start.saturating_add(run);
    }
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

/// The queries of `search_presentation_matches_desktop`: every hint, and results whose scores
/// fall in each tier.
pub const PRESENTATION_QUERIES: [&str; 7] =
    ["", "   ", "ab", " é ", "zzzqqxv", "search", "Same Name"];

/// What the desktop palette shows for `query` (`apps/desktop/src/ui/palette.rs`, through
/// `datalith_vault::search::presentation`): the hint, or per hit its badge label and tier.
#[must_use]
pub fn search_presentation(vault: &FixtureVault) -> Value {
    Value::Array(
        PRESENTATION_QUERIES
            .iter()
            .map(|query| {
                let mut hits = presentation::searchable(query)
                    .map_or_default(|query| vault.catalog.search(query));
                sort_ties_by_path(&mut hits, |hit| hit.score, |hit| hit.path.clone());
                let best = presentation::best_score(hits.iter().map(|hit| hit.score));
                let hint = presentation::hint(query, !hits.is_empty()).map(Hint::text);
                let hits: Vec<Value> = hits
                    .iter()
                    .map(|hit| {
                        let tier = match presentation::score_tier(hit.score, best) {
                            ScoreTier::High => "high",
                            ScoreTier::Medium => "medium",
                            ScoreTier::Low => "low",
                        };
                        json!({
                            "path": vault.relative(&hit.path),
                            "label": presentation::score_label(hit.score),
                            "tier": tier,
                        })
                    })
                    .collect();
                json!({ "query": query, "hint": hint, "hits": hits })
            })
            .collect(),
    )
}

/// Creation times are the machine's: the fixture copy pins modification times only.
/// `file.mtime` is compared as the desktop writes it (SQLite `datetime(.., 'unixepoch')`, UTC).
const UNCONTROLLED_TIME: &str = "file.ctime";

/// What a golden holds in place of a creation time.
pub const MASKED_TIME: &str = "<time>";

fn masked(source: &str, text: String) -> String {
    if source == UNCONTROLLED_TIME {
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

fn summary(summary: &SummaryDisplay) -> Value {
    json!({
        "key": summary.source,
        "label": summary.label,
        "title": summary.title,
        "text": masked(&summary.source, summary.text.clone()),
    })
}

/// Summaries as the layout shows them. A table shows them in a row under its columns, one cell per
/// displayed column with `null` where a column has none, and no row at all when there is no
/// summary (`build_table_footer` and `render_group_header` in
/// `crates/datalith-ui/src/viewers/base/table.rs`). Lists and cards list every entry.
fn summaries(entries: &[SummaryDisplay], table: Option<&[DisplayProperty]>) -> Value {
    match table {
        Some(_) if entries.is_empty() => json!([]),
        Some(order) => Value::Array(
            summary_columns(entries, order)
                .into_iter()
                .map(|entry| entry.map_or(Value::Null, summary))
                .collect(),
        ),
        None => Value::Array(entries.iter().map(summary).collect()),
    }
}

/// One cell as the desktop shows it (`render_editable_cell` and `render_property_cell` in
/// `crates/datalith-ui/src/viewers/base/cells.rs`): an editable cell shows its raw scalar text,
/// any other cell its links or text. Cards never edit.
fn cell(
    vault: &FixtureVault,
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
    cards: bool,
) -> Value {
    let read_only = datalith_vault::source::is_read_only(&vault.root.join(&row.path));
    let has_frontmatter = vault.catalog.has_yaml_frontmatter(&row.path);
    let editable = !cards && cell_editable(snapshot, row, property, read_only, has_frontmatter);
    let text = if editable {
        cell_display_text(snapshot, row, property)
    } else {
        cell_content(snapshot, row, property).text()
    };
    json!({ "text": masked(&property.source, text), "editable": editable })
}

/// A table, list or cards view as the desktop shows it: its layout and columns, then groups with
/// their counts, summaries and rows, then the footer summaries.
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
    let table = (view.view_type == ViewType::Table).then_some(view.order.as_slice());
    let mut groups: Vec<Value> = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut header: Option<(String, usize)> = None;
    let flush = |groups: &mut Vec<Value>, header: Option<(String, usize)>, rows: Vec<Value>| {
        let (heading, count, summary) = header.map_or_else(
            || (Value::Null, rows.len(), json!([])),
            |(label, count)| {
                let summary = summaries(snapshot.group_summaries_for(&label), table);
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
                    object.insert("marker".into(), list_marker(list.markers, *ordinal).into());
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
        "footer": summaries(&snapshot.summaries, table),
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

/// The grant the native apps open the fixture vault under for the graph goldens.
///
/// `graph::build` seeds each node's start position with a hash of its path under the vault root.
/// The desktop's root is the folder the vault lives in; a native app's is the logical mount root
/// of its grant (`datalith_vault::source::provider::Mount`), which depends on the grant only. The
/// goldens are built under that mount root, so the desktop simulation and the app's start from
/// the same positions on every machine, and node paths are written relative to it.
pub const GRAPH_GRANT: &str = "content://parity/graph";

/// A provider that serves nothing: only the mount root of a grant is needed.
struct NoDocuments;

impl DocumentProvider for NoDocuments {
    fn list(&self, _: &Path) -> io::Result<Vec<String>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn is_directory(&self, _: &Path) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn read(&self, _: &Path) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn attributes(&self, _: &Path) -> io::Result<Attributes> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn save(&self, _: &Path, _: Option<&[u8]>, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn mkdir(&self, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The logical root a native app mounts `grant` at: `Mount::new` over the grant's storage key, as
/// `Vault::open` of the native bridges does.
///
/// # Errors
/// Returns an error when the mount refuses the key.
pub fn mount_root(grant: &str) -> Result<PathBuf> {
    let key = datalith_vault::draft::storage_key(grant.as_bytes());
    let mount = Mount::new(&key, Arc::new(NoDocuments))?;
    Ok(mount.root().to_owned())
}

/// A built graph, the class of each node, and the root its node paths are under.
pub struct BuiltGraph {
    pub graph: GraphSnapshot,
    pub classes: Vec<Option<String>>,
    pub root: PathBuf,
}

impl BuiltGraph {
    fn relative(&self, path: &Path) -> String {
        datalith_vault::base::path_text(path.strip_prefix(&self.root).unwrap_or(path))
    }
}

/// The graph of a Base view, with the class of each node.
///
/// It is built as `BaseViewState::update_graph` builds it
/// (`crates/datalith-ui/src/viewers/base/mod.rs`): `graph::build` over the view's snapshot,
/// under the mount root of [`GRAPH_GRANT`]. A node's class is the first class whose filter it
/// matches.
///
/// # Errors
/// Returns an error when the Base cannot be loaded or the view is not a graph.
pub fn graph(vault: &FixtureVault, base: &str, view: &str) -> Result<BuiltGraph> {
    let snapshot = load_base(vault, base, view)?;
    let config = current_view(&snapshot)?
        .as_graph()
        .context("the view is not a graph")?;
    let root = mount_root(GRAPH_GRANT)?;
    let built = graph::build(config, &root, &snapshot);
    let classes = built
        .nodes
        .iter()
        .map(|node| {
            let row = snapshot
                .rows
                .iter()
                .find(|row| root.join(&row.path) == node.path)?;
            let index = row.class_hits.iter().position(|hit| *hit)?;
            config.classes.get(index).map(|class| class.name.clone())
        })
        .collect();
    Ok(BuiltGraph {
        graph: built,
        classes,
        root,
    })
}

/// A style value no Base sets, to find the node fields that fall back to a default.
const PROBE: f32 = 123.0;

/// For each node, the style fields whose value is a default because the Base leaves it unset.
///
/// Only the border width and the hover size are probed: they are the values a touch shell may
/// default differently (the old Android crate's `Vault::graph` sets 1 and 1.25). A field is
/// listed when building with those values set to [`PROBE`] changes it.
fn unset_styles(
    vault: &FixtureVault,
    base: &str,
    view: &str,
    built: &BuiltGraph,
) -> Result<Vec<Vec<&'static str>>> {
    let snapshot = load_base(vault, base, view)?;
    let mut config = current_view(&snapshot)?
        .as_graph()
        .context("the view is not a graph")?
        .clone();
    for style in [&mut config.display.node, &mut config.display.orphan.node] {
        style.hover.size.get_or_insert(PROBE);
        style.border.width.get_or_insert(PROBE);
    }
    let probed = graph::build(&config, &built.root, &snapshot);
    Ok(built
        .graph
        .nodes
        .iter()
        .zip(&probed.nodes)
        .map(|(node, probed)| {
            [
                ("border_width", node.border_width, probed.border_width),
                ("hover_size", node.hover_size, probed.hover_size),
                (
                    "hover_border_width",
                    node.hover_border_width,
                    probed.hover_border_width,
                ),
            ]
            .into_iter()
            .filter(|(_, value, probed)| value.to_bits() != probed.to_bits())
            .map(|(field, _, _)| field)
            .collect()
        })
        .collect())
}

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
/// Each node lists in `unset` the style fields that hold a default because the Base leaves them
/// unset ([`unset_styles`]).
///
/// # Errors
/// Returns an error when the graph cannot be built.
pub fn graph_model(vault: &FixtureVault, base: &str, view: &str) -> Result<Value> {
    let built = graph(vault, base, view)?;
    let unset = unset_styles(vault, base, view, &built)?;
    let nodes = built
        .graph
        .nodes
        .iter()
        .zip(&built.classes)
        .zip(unset)
        .map(|((node, class), unset)| {
            json!({
                "path": built.relative(&node.path),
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
                "unset": unset,
            })
        })
        .collect::<Vec<_>>();
    let graph = &built.graph;
    Ok(json!({
        "base": base,
        "view": view,
        "grant": GRAPH_GRANT,
        "nodes": nodes,
        "edges": graph
            .edges
            .iter()
            .map(|edge| json!([edge.source, edge.target, edge.reciprocal]))
            .collect::<Vec<_>>(),
        "legend": graph
            .legend
            .iter()
            .map(|entry| json!({ "name": entry.name, "color": color(entry.color) }))
            .collect::<Vec<_>>(),
        "physics": {
            "center_strength": number(graph.physics.center.strength),
            "repulsion_strength": number(graph.physics.repulsion.strength),
            "link_strength": number(graph.physics.link.strength),
            "link_distance": number(graph.physics.link.distance),
        },
        "edge": { "color": color(graph.edge_color), "width": number(graph.edge_width) },
        "edge_hover_outgoing": edge_style(graph.edge_hover_outgoing),
        "edge_hover_incoming": edge_style(graph.edge_hover_incoming),
        "edge_hover_both": edge_style(graph.edge_hover_both),
        "arrow": graph.arrow,
        "summaries": graph.summaries,
    }))
}

/// Simulation steps of `graph_layout_matches_desktop`.
pub const LAYOUT_STEPS: usize = 300;

/// Node positions after [`LAYOUT_STEPS`] frames of an untouched graph.
///
/// The layout starts from the start positions of [`graph`]; the desktop steps
/// `Simulation::default()` once per frame with no pinned node (`GraphState::render_canvas` in
/// `crates/datalith-ui/src/viewers/base/graph/mod.rs`).
///
/// # Errors
/// Returns an error when the graph cannot be built.
pub fn graph_layout(vault: &FixtureVault, base: &str, view: &str) -> Result<Value> {
    let mut built = graph(vault, base, view)?;
    let mut simulation = Simulation::default();
    for _ in 0..LAYOUT_STEPS {
        simulation.step(&mut built.graph, None);
    }
    Ok(json!({
        "base": base,
        "view": view,
        "grant": GRAPH_GRANT,
        "steps": LAYOUT_STEPS,
        "sleeping": simulation.is_sleeping(),
        "positions": built
            .graph
            .nodes
            .iter()
            .map(|node| json!([built.relative(&node.path), number(node.position.x), number(node.position.y)]))
            .collect::<Vec<_>>(),
    }))
}

/// The cases of `wikilink_context_and_targets_match_desktop`.
///
/// Each is the note being edited and its text with the last `|` at the caret: duplicated
/// names, a folder query, a query under the 3-character minimum, a labelled and a closed link,
/// an anchor, a CJK query, a surrogate pair before the link, a caret before `]]`, a link on a
/// middle line, the edited note itself, and more matches than `MAX_SUGGESTIONS`.
pub const WIKILINK_CASES: [(&str, &str); 12] = [
    ("parity/Lists.md", "See [[Same Na|"),
    ("parity/Lists.md", "See [[notes/Same|"),
    ("parity/Lists.md", "See [[Sur|]] later"),
    ("parity/Lists.md", "🦀 [[Surro|"),
    ("parity/Lists.md", "See [[Su|"),
    ("parity/Lists.md", "See [[Same Name|label|"),
    ("parity/Lists.md", "See [[Same Name]] |"),
    ("parity/Lists.md", "See [[Node 0|"),
    ("parity/Lists.md", "日本 [[日本語|"),
    ("parity/Surrogates.md", "[[Surrogates|"),
    ("parity/Lists.md", "first line\n[[Welc|\nlast"),
    ("parity/Lists.md", "[[Shortcuts#Keys|"),
];

/// The wiki link the desktop popup finds at the caret, its suggestions and what they insert.
///
/// It follows `refresh` and `accept` in `crates/datalith-ui/src/editors/markdown/wikilink.rs`,
/// with every range in bytes and in UTF-16 units for the mobile widgets.
///
/// # Errors
/// Returns an error when an offset of a case is not a character boundary.
pub fn wikilink_targets(vault: &FixtureVault) -> Result<Value> {
    use datalith_core::markdown::edit::{byte_to_utf16, wikilink};

    let utf16 = |text: &str, offset: usize| {
        byte_to_utf16(text, offset).context("offset inside a character")
    };
    let mut cases = Vec::new();
    for (note, marked) in WIKILINK_CASES {
        let caret = marked.rfind('|').context("a caret")?;
        let mut text = marked.to_owned();
        text.replace_range(caret..=caret, "");
        let source = vault.root.join(note);
        let link = wikilink::suggestion_context(&text, &(caret..caret));
        let mut suggestions = Vec::new();
        if let Some(link) = &link {
            for item in vault.catalog.suggest_wiki_links(
                &link.query,
                Some(&source),
                wikilink::MAX_SUGGESTIONS,
            ) {
                let target = vault.catalog.wiki_link_target(&item.path, &item.label);
                let plan = wikilink::accept(link, &target);
                let after = plan.apply(&text).context("accept fits the text")?;
                // The desktop's own insertion: `[[target]]` over the link's range.
                let mut desktop = text.clone();
                desktop.replace_range(link.range.clone(), &format!("[[{target}]]"));
                anyhow::ensure!(
                    after == desktop,
                    "accept differs from the desktop's insertion"
                );
                suggestions.push(json!({
                    "label": item.label,
                    "detail": item.detail,
                    "path": item.path,
                    "target": target,
                    "text": after,
                    "caret": plan.selection.start,
                    "caret_utf16": utf16(&after, plan.selection.start)?,
                }));
            }
        }
        let context = match &link {
            Some(link) => json!({
                "query": link.query,
                "range": [link.range.start, link.range.end],
                "range_utf16": [utf16(&text, link.range.start)?, utf16(&text, link.range.end)?],
            }),
            None => Value::Null,
        };
        cases.push(json!({
            "note": note,
            "text": text,
            "caret": caret,
            "caret_utf16": utf16(&text, caret)?,
            "context": context,
            "suggestions": suggestions,
        }));
    }
    Ok(Value::Array(cases))
}

/// The board of `kanban_matches_desktop`.
pub const KANBAN: (&str, &str) = ("examples/bases/Library.base", "Reading board");

/// A board as the desktop shows it (`render_kanban` in `datalith-ui`'s `viewers/base/kanban.rs`).
///
/// Its columns in order, each with its label, count, typed value and cards, and what a card
/// dropped there does (`datalith_vault::base::kanban`). `create_folder` is where a new card goes when its column
/// names no folder (mobile, §11 decision 12).
///
/// # Errors
/// Returns an error when the Base cannot be loaded or the view is not a board.
pub fn kanban(vault: &FixtureVault, base: &str, view_name: &str) -> Result<Value> {
    use datalith_vault::base::kanban::{self, KanbanDrop};
    let snapshot = load_base(vault, base, view_name)?;
    let view = current_view(&snapshot)?;
    view.as_kanban().context("the view is not a board")?;
    let columns: Vec<Value> = kanban::build_columns(&snapshot, view)
        .into_iter()
        .map(|column| {
            let cards: Vec<Value> = column
                .rows
                .iter()
                .filter_map(|index| snapshot.rows.get(*index))
                .map(|row| {
                    let read_only =
                        datalith_vault::source::is_read_only(&vault.root.join(&row.path));
                    let frontmatter = vault.catalog.has_yaml_frontmatter(&row.path);
                    json!({
                        "path": datalith_vault::base::path_text(&row.path),
                        "draggable": kanban::card_draggable(view, read_only, frontmatter),
                    })
                })
                .collect();
            let drop = match kanban::drop_action(view, &column.raw) {
                Some(KanbanDrop::Move { folder }) => json!({ "move": folder }),
                Some(KanbanDrop::SetProperty { key, value }) => {
                    json!({ "set": key, "value": value })
                }
                None => Value::Null,
            };
            json!({
                "label": column.label,
                "count": column.count,
                "value": column.raw,
                "cards": cards,
                "drop": drop,
            })
        })
        .collect();
    let folder = base.rsplit_once('/').map_or("", |(folder, _)| folder);
    Ok(json!({
        "base": base,
        "view": view_name,
        "columns": columns,
        "create_folder": kanban::creation_folder(&snapshot.definition, view, folder),
    }))
}
