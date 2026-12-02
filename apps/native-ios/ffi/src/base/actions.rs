use datalith_core::base::BaseView;
use datalith_vault::{file_ops, path};
use serde_json::Value;
use std::io::Write as _;
use std::path::Path;

use super::cells::{edited_value, format_scalar_text};
use super::presentation::{editable, groups, note_source, writable_row};
use super::snapshot::{Projection, load_snapshot, path_text};
use super::{NativeBase, failure, selected};
use crate::{VaultError, file_actions::validate_name};

impl NativeBase {
    /// Resolve stable path/property/column keys against a fresh query under the
    /// vault edit lock. Visible row indices may already have changed in Swift.
    fn mutate<T>(
        &self,
        name: &str,
        action: impl FnOnce(&BaseView, &Projection) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        self.vault.ensure_writable()?;
        let _guard = self
            .vault
            .base_edits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let definition = self.definition()?;
        let view = selected(&definition, name)?;
        let projection = pollster::block_on(load_snapshot(&definition, view, &self.vault.catalog))
            .map_err(failure)?;
        action(view, &projection)
    }

    fn set_property(
        &self,
        path: &str,
        property: &str,
        value: Option<&Value>,
    ) -> Result<(), VaultError> {
        let path = self.vault.file(path)?;
        file_ops::update_frontmatter(&path, property, value).map_err(failure)?;
        self.vault.catalog.refresh_paths(vec![path]);
        Ok(())
    }
}

fn column(
    view: &BaseView,
    projection: &Projection,
    raw_json: &str,
) -> Result<(String, Value), VaultError> {
    let source = &view
        .as_kanban()
        .ok_or_else(|| failure("Not a kanban view"))?
        .group
        .property
        .source;
    if source != "file.folder" && !note_source(source) {
        return Err(failure("This group is read-only"));
    }
    let group = groups(view, projection)
        .into_iter()
        .find(|group| group.raw_json == raw_json)
        .ok_or_else(|| failure("Column is no longer available"))?;
    let raw = serde_json::from_str(&group.raw_json).map_err(failure)?;
    Ok((source.clone(), raw))
}

#[uniffi::export]
impl NativeBase {
    /// # Errors
    /// Returns the desktop validation text, or a stale, ineligible or unwritable cell error.
    // Source: crates/datalith-ui/src/viewers/base/mod.rs (commit_cell_edit).
    pub fn edit_cell(
        &self,
        view_name: &str,
        path: &str,
        property: &str,
        text: &str,
    ) -> Result<(), VaultError> {
        self.mutate(view_name, |view, projection| {
            let row = projection
                .rows
                .iter()
                .find(|r| r.path == Path::new(path))
                .ok_or_else(|| failure("No data to edit"))?;
            if !self.vault.catalog.has_yaml_frontmatter(&row.path) {
                return Err(failure("This file type has no YAML frontmatter"));
            }
            let value = projection.value(row, property);
            if !view.order.iter().any(|p| p.source == property)
                || !editable(property, value, writable_row(&self.vault, &row.path))
            {
                return Err(failure(if value.is_array() || value.is_object() {
                    "This property requires a structured value"
                } else {
                    "This cell is read-only"
                }));
            }
            if text == format_scalar_text(value) {
                return Ok(());
            }
            let value = edited_value(Some(value), text).map_err(failure)?;
            self.set_property(path, property, value.as_ref())
        })
    }

    /// # Errors
    /// The note and destination column must still belong to this board and be writable.
    // Source: crates/datalith-ui/src/viewers/base/kanban.rs (drop_card_on_column).
    pub fn move_card(
        &self,
        view_name: &str,
        path: &str,
        column_raw_json: &str,
    ) -> Result<String, VaultError> {
        self.mutate(view_name, |view, projection| {
            let (source, raw) = column(view, projection, column_raw_json)?;
            let row = projection
                .rows
                .iter()
                .find(|r| r.path == Path::new(path))
                .ok_or_else(|| failure("Card is no longer available"))?;
            if !writable_row(&self.vault, &row.path) {
                return Err(failure("This file is read-only"));
            }
            if source == "file.folder" {
                let parent = raw.as_str().unwrap_or_default();
                let folder = self.vault.folder(parent)?;
                let old = self.vault.file(path)?;
                if old.parent() == Some(&folder) {
                    return Ok(path.into());
                }
                let destination = path::unique_path(
                    &folder,
                    old.file_name()
                        .and_then(|n| n.to_str())
                        .ok_or(VaultError::InvalidPath)?,
                );
                return self.vault.relocate(
                    path,
                    parent,
                    destination
                        .file_name()
                        .and_then(|n| n.to_str())
                        .ok_or(VaultError::InvalidPath)?,
                );
            }
            if !self.vault.catalog.has_yaml_frontmatter(&row.path) {
                return Err(failure("This file type has no YAML frontmatter"));
            }
            self.set_property(path, &source, (!raw.is_null()).then_some(&raw))?;
            Ok(path_text(&row.path))
        })
    }

    /// A blank title uses “New Note”. The returned vault-relative path can be
    /// excluded by the board's filters, as on desktop.
    /// # Errors
    /// The board, column and title must allow creating a note.
    // Source: crates/datalith-ui/src/viewers/base/kanban.rs (create_kanban_card).
    pub fn create_card(
        &self,
        view_name: &str,
        column_raw_json: &str,
        title: &str,
    ) -> Result<String, VaultError> {
        self.mutate(view_name, |view, projection| {
            let (source, raw) = column(view, projection, column_raw_json)?;
            let parent = if source == "file.folder" {
                raw.as_str().unwrap_or_default()
            } else {
                ""
            };
            let folder = self.vault.folder(parent)?;
            let title = if title.trim().is_empty() {
                "New Note"
            } else {
                title.trim()
            };
            validate_name(title)?;
            // Publish the complete note atomically. Duplicate titles follow desktop numbering.
            let mut file = tempfile::NamedTempFile::new_in(&folder)?;
            if source != "file.folder" && !raw.is_null() {
                let mapping = std::collections::BTreeMap::from([(source, raw)]);
                let yaml = yaml_serde::to_string(&mapping).map_err(failure)?;
                write!(file, "---\n{}\n---\n", yaml.trim())?;
            }
            let mut target = folder.join(format!("{title}.md"));
            for suffix in 1_u64.. {
                match file.persist_noclobber(&target) {
                    Ok(_) => return self.vault.record_path(target),
                    Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                        file = error.file;
                        target = folder.join(format!("{title} {suffix}.md"));
                    }
                    Err(error) => return Err(error.error.into()),
                }
            }
            Err(failure("No available note name"))
        })
    }
}
