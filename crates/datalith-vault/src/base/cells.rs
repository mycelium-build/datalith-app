//! What a Base view shows in its cells, list markers and summary rows, apart from how it draws
//! them: the desktop renders these values, and the parity harness pins them.

use std::path::Path;

use datalith_core::base::{DisplayProperty, ListMarkers};
use serde_json::Value;

use super::{BaseRow, BaseSnapshot, SummaryDisplay, file_name, format_scalar_text, path_text};

/// A link shown in a cell: its label and the target it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellLink {
    pub label: String,
    pub target: String,
}

/// What a cell shows when it offers no inline editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellContent {
    /// No value: an empty cell.
    Empty,
    /// One link: the file name of `file.name`, or a `[[target|label]]` value.
    Link(CellLink),
    /// `file.links`: one link per target, named by its file name.
    Links(Vec<CellLink>),
    /// Any other value, as `format_scalar_text` writes it.
    Text(String),
}

impl CellContent {
    /// The plain text of the cell; links are joined with ", ".
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Link(link) => link.label.clone(),
            Self::Links(links) => links
                .iter()
                .map(|link| link.label.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            Self::Text(text) => text.clone(),
        }
    }
}

/// The content of a cell shown without an edit affordance.
#[must_use]
pub fn cell_content(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
) -> CellContent {
    if property.source == "file.name" {
        return CellContent::Link(CellLink {
            label: file_name(&row.path).unwrap_or_default().to_owned(),
            target: path_text(&row.path),
        });
    }
    let Some(value) = snapshot.projection_value(row, &property.source) else {
        return CellContent::Empty;
    };
    if property.source == "file.links" {
        let targets = value
            .as_str()
            .map_or_else(Vec::new, |text| text.split(", ").collect::<Vec<_>>());
        return CellContent::Links(
            targets
                .into_iter()
                .map(|target| CellLink {
                    label: file_name(Path::new(target)).unwrap_or(target).to_owned(),
                    target: target.to_owned(),
                })
                .collect(),
        );
    }
    if let Some((label, target)) = wikilink_parts(value) {
        return CellContent::Link(CellLink { label, target });
    }
    CellContent::Text(format_scalar_text(value))
}

/// Splits a `[[target|label]]` value into its label and its target.
#[must_use]
pub fn wikilink_parts(value: &Value) -> Option<(String, String)> {
    let raw = value.as_str()?;
    let inner = raw.strip_prefix("[[")?.strip_suffix("]]")?;
    let (target, label) = inner.split_once('|').unwrap_or((inner, inner));
    Some((label.to_owned(), target.to_owned()))
}

/// The text an editable cell shows and starts editing from: the raw scalar text.
#[must_use]
pub fn cell_display_text(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
) -> String {
    if property.source == "file.name" {
        return file_name(&row.path).unwrap_or_default().to_owned();
    }
    snapshot
        .projection_value(row, &property.source)
        .map_or_else(String::new, format_scalar_text)
}

/// Whether a property can be written back to a note: no file or formula value, and the note
/// has front matter.
#[must_use]
pub fn editable_source(source: &str, has_frontmatter: bool) -> bool {
    if source.starts_with("file.") || source.starts_with("formula.") {
        return false;
    }
    has_frontmatter
}

/// Whether a table or list cell offers inline editing: a writable note, an editable source, and
/// a value that is neither a list nor an object.
#[must_use]
pub fn cell_editable(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
    read_only: bool,
    has_frontmatter: bool,
) -> bool {
    !read_only
        && editable_source(&property.source, has_frontmatter)
        && !matches!(
            snapshot.projection_value(row, &property.source),
            Some(Value::Array(_) | Value::Object(_))
        )
}

/// The marker in front of a list row or a list group header; `ordinal` counts from 0.
#[must_use]
pub fn list_marker(markers: ListMarkers, ordinal: usize) -> String {
    match markers {
        ListMarkers::Bullets => "• ".to_owned(),
        ListMarkers::Numbers => format!("{}. ", ordinal.saturating_add(1)),
        ListMarkers::None => String::new(),
    }
}

/// A table summary row: one entry per displayed column, in column order, `None` where the
/// column has no summary.
#[must_use]
pub fn summary_columns<'a>(
    summaries: &'a [SummaryDisplay],
    order: &[DisplayProperty],
) -> Vec<Option<&'a SummaryDisplay>> {
    order
        .iter()
        .map(|property| {
            summaries
                .iter()
                .find(|display| display.source == property.source)
        })
        .collect()
}
