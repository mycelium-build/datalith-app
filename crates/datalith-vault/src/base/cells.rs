//! What a Base view shows in its cells, list markers and summary rows, apart from how it draws
//! them: the desktop renders these values, and the parity harness pins them.

use std::path::Path;

use datalith_core::base::{DisplayProperty, ListMarkers};
use datalith_core::filter::PropertyPath;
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

/// The front matter key a cell of `property` writes.
///
/// The note property's own name, `rating` for `rating` and `note.rating` alike. `None` for a file
/// or formula value, and for a nested path (`note.review.owner`), which a top-level key cannot
/// hold.
#[must_use]
pub fn frontmatter_key(property: &DisplayProperty) -> Option<&str> {
    match &property.path {
        PropertyPath::Note(keys) => match keys.as_slice() {
            [key] => Some(key),
            _ => None,
        },
        PropertyPath::File(_) | PropertyPath::Formula(_) => None,
    }
}

/// Whether a table or list cell offers inline editing: a writable note, an editable source with
/// a front matter key, and a value that is neither a list nor an object.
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
        && frontmatter_key(property).is_some()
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

/// The value an edited cell writes back, from the text typed over `original`: a number or a
/// boolean keeps its type, anything else is text, and empty text removes the property (`None`).
///
/// # Errors
/// The text is not a number where the value was one, not `true` or `false` where it was a
/// boolean, or the value is a list or an object.
pub fn edited_value(original: Option<&Value>, text: &str) -> anyhow::Result<Option<Value>> {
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
mod edit_tests {
    use super::edited_value;
    use serde_json::json;

    #[test]
    fn edits_preserve_scalar_types() {
        for (original, text, expected) in [
            (json!(5), "6", json!(6)),
            (json!("5"), "6", json!("6")),
            (json!(false), "true", json!(true)),
        ] {
            assert_eq!(edited_value(Some(&original), text).unwrap(), Some(expected));
        }
        assert!(edited_value(Some(&json!(5)), "unknown").is_err());
    }
}

/// The desktop's cell edit rule, as both the desktop and the mobile core call it (architecture
/// §7.4): which sources write back, and what typed text becomes.
#[cfg(test)]
mod cell_editing {
    use super::{editable_source, edited_value};
    use serde_json::{Value, json};

    /// An original value, the text typed over it, and the value written or the error shown.
    type Case<'a> = (Value, &'a str, Result<Option<Value>, &'a str>);

    #[test]
    fn cell_editing_matches_desktop() {
        // Eligibility: a note's own property, in a note with front matter.
        for (source, frontmatter, editable) in [
            ("rating", true, true),
            ("note.rating", true, true),
            ("rating", false, false),
            ("file.name", true, false),
            ("file.mtime", true, false),
            ("formula.score", true, false),
        ] {
            assert_eq!(
                editable_source(source, frontmatter),
                editable,
                "{source} with front matter {frontmatter}"
            );
        }
        // Validation: the original value's type is kept, empty text removes the property.
        let cases: [Case<'_>; 9] = [
            (json!(3), "8", Ok(Some(json!(8)))),
            (json!(3), " 2.5 ", Ok(Some(json!(2.5)))),
            (json!(3), "x", Err("Enter a valid number")),
            (json!(false), "true", Ok(Some(json!(true)))),
            (json!(true), "yes", Err("Enter true or false")),
            (json!("To read"), "Reading", Ok(Some(json!("Reading")))),
            (Value::Null, "7", Ok(Some(json!("7")))),
            (
                json!(["a"]),
                "a",
                Err("This property requires a structured value"),
            ),
            (json!(3), "", Ok(None)),
        ];
        for (original, text, expected) in cases {
            let got = edited_value(Some(&original), text).map_err(|error| error.to_string());
            assert_eq!(
                got,
                expected.map_err(str::to_owned),
                "{original} edited to {text:?}"
            );
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::frontmatter_key;
    use datalith_core::base::DisplayProperty;

    #[test]
    fn a_cell_writes_the_note_property_it_names() {
        for (source, key) in [
            ("rating", Some("rating")),
            ("note.rating", Some("rating")),
            ("note.review.owner", None),
            ("review.owner", None),
            ("file.name", None),
            ("formula.score", None),
        ] {
            let property = DisplayProperty {
                source: source.to_owned(),
                path: datalith_core::filter::parse_property(source)
                    .unwrap_or_else(|error| panic!("{error}")),
            };
            assert_eq!(frontmatter_key(&property), key, "{source}");
        }
    }
}
