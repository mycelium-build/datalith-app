//! Graph snapshot construction from Base query rows.

use std::collections::HashSet;
use std::path::PathBuf;

use super::model::{
    BASE_NODE_RADIUS, border_width, hover_border_width, incoming_link_scale,
    resolve_class_node_style,
};
use datalith_core::base::{ClassStyle, DirectionalEdgeHoverStyle, GraphClass, GraphConfig};

use super::super::snapshot::BaseRow;
use super::{GraphData, GraphEdge, GraphEdgeStyle, GraphLegendEntry, GraphNode, GraphSnapshot};
// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
#[allow(clippy::too_many_lines)]
pub(in crate::base) fn build(config: &GraphConfig, rows: &[BaseRow]) -> GraphSnapshot {
    let mut nodes: Vec<GraphCandidate> = Vec::new();
    let mut raw_edges: Vec<(PathBuf, PathBuf)> = Vec::new();
    for row in rows {
        let source = row.path.clone();
        for link in &row.links {
            raw_edges.push((source.clone(), PathBuf::from(link)));
        }
        nodes.push(GraphCandidate {
            path: source,
            class_index: row.class_hits.iter().position(|hit| *hit),
        });
    }

    let selected: HashSet<_> = nodes.iter().map(|node| node.path.clone()).collect();
    let mut edges = deduplicate_edges(raw_edges, &selected);
    let connected: HashSet<_> = edges
        .iter()
        .flat_map(|(source, target)| [source.clone(), target.clone()])
        .collect();

    if !config.display.orphan.show {
        nodes.retain(|node| connected.contains(&node.path));
        let visible: HashSet<_> = nodes.iter().map(|node| node.path.clone()).collect();
        edges.retain(|(source, target)| visible.contains(source) && visible.contains(target));
    }

    let indices: std::collections::HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.path.clone(), index))
        .collect();
    let mut view_edges: Vec<_> = edges
        .iter()
        .filter_map(|(source, target)| {
            Some(GraphEdge {
                source: u32::try_from(*indices.get(source)?).ok()?,
                target: u32::try_from(*indices.get(target)?).ok()?,
                reciprocal: false,
            })
        })
        .collect();
    let directed_edges: HashSet<_> = view_edges
        .iter()
        .map(|edge| (edge.source, edge.target))
        .collect();
    for edge in &mut view_edges {
        edge.reciprocal = directed_edges.contains(&(edge.target, edge.source));
    }
    let mut incoming = vec![0_usize; nodes.len()];
    for edge in &view_edges {
        if let Some(count) = usize::try_from(edge.target)
            .ok()
            .and_then(|i| incoming.get_mut(i))
        {
            *count = count.saturating_add(1);
        }
    }

    let nodes: Vec<_> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| view_node(config, &connected, &incoming, index, node))
        .collect();

    let edge_width = config.display.edge.width.unwrap_or(1.0);
    let hover = &config.display.edge.hover.direction;
    let legend = if config.display.legend {
        config
            .classes
            .iter()
            .map(|class| GraphLegendEntry {
                name: class.name.clone(),
                color: class
                    .node
                    .color
                    .or(config.display.node.color)
                    .map(Into::into),
            })
            .collect()
    } else {
        Vec::new()
    };
    GraphSnapshot {
        physics: config.physics,
        data: GraphData {
            nodes,
            edges: view_edges,
            edge: GraphEdgeStyle {
                color: config.display.edge.color.map(Into::into),
                width: edge_width,
            },
            outgoing: edge_hover_style(&hover.outgoing, edge_width),
            incoming: edge_hover_style(&hover.incoming, edge_width),
            both: edge_hover_style(&hover.both, edge_width),
            arrow: config.display.edge.arrow,
            legend,
        },
    }
}

/// One node candidate returned by the catalog.
// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
struct GraphCandidate {
    /// Vault-relative path (shared by node and edge keys).
    path: PathBuf,
    /// Index of the first matching class, or `None` for the default style.
    class_index: Option<usize>,
}

// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
fn class_style(classes: &[GraphClass], index: Option<usize>) -> Option<&ClassStyle> {
    index.and_then(|index| classes.get(index).map(|class| &class.node))
}

// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
fn edge_hover_style(style: &DirectionalEdgeHoverStyle, edge_width: f32) -> GraphEdgeStyle {
    GraphEdgeStyle {
        color: style.color.map(Into::into),
        width: style.width.unwrap_or(edge_width),
    }
}

/// Keeps only edges between selected nodes; self-loops and duplicates drop.
// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
fn deduplicate_edges(
    edges: impl IntoIterator<Item = (PathBuf, PathBuf)>,
    selected: &HashSet<PathBuf>,
) -> Vec<(PathBuf, PathBuf)> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for (source, target) in edges {
        if source == target
            || !selected.contains(&source)
            || !selected.contains(&target)
            || !seen.insert((source.clone(), target.clone()))
        {
            continue;
        }
        unique.push((source, target));
    }
    unique
}

// Source: crates/datalith-ui/src/viewers/base/graph/snapshot.rs
fn view_node(
    config: &GraphConfig,
    connected: &HashSet<PathBuf>,
    incoming: &[usize],
    index: usize,
    node: &GraphCandidate,
) -> GraphNode {
    let orphan = !connected.contains(&node.path);
    let style = if orphan {
        config.display.orphan.node.clone()
    } else {
        let class = class_style(&config.classes, node.class_index);
        resolve_class_node_style(&config.display.node, class)
    };
    let degree_scale = if style.proportional {
        incoming
            .get(index)
            .copied()
            .map_or(1.0, incoming_link_scale)
    } else {
        1.0
    };
    let radius = BASE_NODE_RADIUS * style.size.unwrap_or(1.0) * degree_scale;
    let path_string = node.path.to_string_lossy().replace('\\', "/");
    let label = node
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_string();
    GraphNode {
        label,
        path: path_string,
        category: node
            .class_index
            .and_then(|i| config.classes.get(i))
            .map(|class| class.name.clone()),
        orphan,
        color: style.color.map(Into::into),
        border_color: style.border.color.map(Into::into),
        border_width: border_width(&style.border),
        hover_color: style.hover.color.map(Into::into),
        hover_size: style.hover.size.unwrap_or(1.0),
        hover_border_color: style
            .hover
            .border
            .color
            .or(style.border.color)
            .map(Into::into),
        hover_border_width: hover_border_width(&style.border, &style.hover.border),
        radius,
    }
}
