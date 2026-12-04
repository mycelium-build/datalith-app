//! The kanban board's rules, apart from how it draws them: its columns, which cards move, where a
//! dropped card goes and where a new card is created. The desktop board and the mobile core both
//! call these.

use std::path::{Path, PathBuf};

use datalith_core::base::{BaseDefinition, BaseView};
use datalith_core::expr::{CmpOp, Expr, FileField, LogicOp, PropertyRef};
use datalith_core::filter::Filter;
use serde_json::Value;

use super::{BaseItem, BaseSnapshot};

/// A column of the board: one group of the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanColumn {
    pub label: String,
    pub count: usize,
    pub ordinal: usize,
    /// Indices into `BaseSnapshot::rows`, in order.
    pub rows: Vec<usize>,
    /// The typed group value, used when creating or moving cards.
    pub raw: Value,
}

/// The board's columns, from the snapshot's groups. Each column's raw group value comes from its
/// own first row.
#[must_use]
pub fn build_columns(snapshot: &BaseSnapshot, view: &BaseView) -> Vec<KanbanColumn> {
    let group_source = view
        .as_kanban()
        .map_or_default(|config| config.group.property.source.clone());
    let mut columns: Vec<KanbanColumn> = Vec::new();
    for item in &snapshot.items {
        match item {
            BaseItem::Header {
                label,
                count,
                ordinal,
                ..
            } => {
                columns.push(KanbanColumn {
                    label: label.clone(),
                    count: *count,
                    ordinal: *ordinal,
                    rows: Vec::new(),
                    raw: Value::Null,
                });
            }
            BaseItem::Row { index, .. } => {
                if let Some(column) = columns.last_mut() {
                    column.rows.push(*index);
                }
            }
        }
    }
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

/// Where a note dropped on a folder column goes: `None` when it is already in that folder, else
/// its name in the folder, numbered when taken.
#[must_use]
pub fn folder_drop_destination(note: &Path, folder: &Path) -> Option<PathBuf> {
    if note.parent() == Some(folder) {
        return None;
    }
    Some(crate::path::unique_path(
        folder,
        &note.file_name()?.to_string_lossy(),
    ))
}

/// The board groups by folder: a drop moves the file.
#[must_use]
pub fn is_folder_group(view: &BaseView) -> bool {
    view.as_kanban()
        .is_some_and(|config| config.group.property.source == "file.folder")
}

/// The board groups by a property a note can hold: a drop writes it. A nested path
/// (`note.review.owner`) has no front matter key to write, so its board refuses drops.
#[must_use]
pub fn is_property_group(view: &BaseView) -> bool {
    group_key(view).is_some()
}

/// The front matter key a property board writes: `status` for `status` and `note.status` alike.
fn group_key(view: &BaseView) -> Option<String> {
    let config = view.as_kanban()?;
    super::frontmatter_key(&config.group.property).map(str::to_owned)
}

/// Whether a card can be dragged to another column: a writable file, on a folder board, or on a
/// property board when the note has front matter.
#[must_use]
pub fn card_draggable(view: &BaseView, read_only: bool, has_frontmatter: bool) -> bool {
    if read_only {
        return false;
    }
    is_folder_group(view) || (is_property_group(view) && has_frontmatter)
}

/// What dropping a card on the column of `raw` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KanbanDrop {
    /// Move the file into this folder, vault-relative.
    Move { folder: String },
    /// Write `key` in the note's front matter; `None` removes it (the Empty column).
    SetProperty { key: String, value: Option<Value> },
}

/// The drop rule: a folder board moves the file, a property board writes the group value; any
/// other board refuses the drop.
#[must_use]
pub fn drop_action(view: &BaseView, raw: &Value) -> Option<KanbanDrop> {
    if is_folder_group(view) {
        return Some(KanbanDrop::Move {
            folder: raw.as_str().unwrap_or_default().to_owned(),
        });
    }
    let key = group_key(view)?;
    Some(KanbanDrop::SetProperty {
        key,
        value: (!raw.is_null()).then(|| raw.clone()),
    })
}

/// Where a new card of the column of `raw` goes, and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardTarget {
    /// The folder of a folder board's column, vault-relative; `None`: the board's default.
    pub folder: Option<String>,
    /// The group value the new note holds in its front matter, on a property board.
    pub property: Option<(String, Value)>,
}

/// The create rule: a folder board creates in the column's folder, a property board writes the
/// column's value into the new note; any other board creates nothing.
#[must_use]
pub fn card_target(view: &BaseView, raw: &Value) -> Option<CardTarget> {
    if is_folder_group(view) {
        return Some(CardTarget {
            folder: Some(raw.as_str().unwrap_or_default().to_owned()),
            property: None,
        });
    }
    let key = group_key(view)?;
    Some(CardTarget {
        folder: None,
        property: (!raw.is_null()).then(|| (key, raw.clone())),
    })
}

/// The folder a new card goes in when its column names none (mobile, §11 decision 12): the folder
/// the Base's filters require, else the Base's own folder (`base_folder`, vault-relative).
#[must_use]
pub fn creation_folder(definition: &BaseDefinition, view: &BaseView, base_folder: &str) -> String {
    narrower(
        filter_folder(&definition.filters),
        filter_folder(&view.filters),
    )
    .unwrap_or(base_folder)
    .to_owned()
}

/// A conjunction may narrow an enclosing folder. An alternative only determines a destination if
/// every branch implies the same folder.
fn narrower<'a>(left: Option<&'a str>, right: Option<&'a str>) -> Option<&'a str> {
    match (left, right) {
        (Some(a), Some(b)) if Path::new(a).starts_with(b) => Some(a),
        (Some(a), Some(b)) if Path::new(b).starts_with(a) => Some(b),
        (Some(_), Some(_)) => None,
        _ => left.or(right),
    }
}

fn expr_folder(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Call(name, args) if name == "file.inFolder" => match args.as_slice() {
            [Expr::Text(folder)] => Some(folder),
            _ => None,
        },
        Expr::Compare {
            op: CmpOp::Equal,
            left,
            right,
        } => match (&**left, &**right) {
            (Expr::Property(PropertyRef::File(FileField::Folder)), Expr::Text(folder))
            | (Expr::Text(folder), Expr::Property(PropertyRef::File(FileField::Folder))) => {
                Some(folder)
            }
            _ => None,
        },
        Expr::Logic {
            op: LogicOp::And,
            left,
            right,
        } => narrower(expr_folder(left), expr_folder(right)),
        Expr::Logic {
            op: LogicOp::Or,
            left,
            right,
        } => expr_folder(left).filter(|a| Some(*a) == expr_folder(right)),
        _ => None,
    }
}

fn filter_folder(filter: &Filter) -> Option<&str> {
    match filter {
        Filter::Expression(e) => expr_folder(&e.expr),
        Filter::And(filters) => {
            let mut folder = None;
            for candidate in filters.iter().filter_map(filter_folder) {
                folder = Some(narrower(folder, Some(candidate))?);
            }
            folder
        }
        Filter::Or(filters) => {
            let (first, rest) = filters.split_first()?;
            filter_folder(first)
                .filter(|f| rest.iter().all(|other| filter_folder(other) == Some(*f)))
        }
        Filter::MatchAll | Filter::Not(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_folder, folder_drop_destination};
    use datalith_core::filter::Filter;
    use std::path::Path;

    #[test]
    fn dropping_in_current_folder_keeps_filename() {
        let folder = Path::new("Books");
        assert_eq!(
            folder_drop_destination(&folder.join("Note.md"), folder),
            None
        );
    }

    #[test]
    fn only_a_folder_required_by_the_filter_is_a_creation_destination() {
        for (yaml, expected) in [
            (
                r#"{and: ['file.inFolder("Notes")', 'file.folder == "Notes/Books"']}"#,
                Some("Notes/Books"),
            ),
            (
                r#"{or: ['file.inFolder("Notes")', 'file.inFolder("Work")']}"#,
                None,
            ),
            (r#"{not: 'file.inFolder("Notes")'}"#, None),
        ] {
            let filter: Filter = yaml_serde::from_str(yaml).unwrap();
            assert_eq!(filter_folder(&filter), expected);
        }
    }
}
