use super::{BaseRequest, BaseRow, DisplayProperty, PropertyPath, ResultSet, Value, base};
use crate::{MobileCatalog, MobileVault, Relocation, VaultError};
use std::sync::{Arc, Mutex};

/// One exact before/after pair bound to the vault that supplied the row.
#[derive(uniffi::Object)]
pub struct BaseEdit {
    pub(super) vault: Arc<MobileVault>,
    pub(super) path: String,
    pub(super) original: String,
    pub(super) source: String,
    pub(super) folder: Option<FolderMove>,
}
pub(super) struct FolderMove {
    pub(super) catalog: Arc<MobileCatalog>,
    pub(super) destination: String,
    pub(super) result: Mutex<Option<(Relocation, String)>>,
}

impl FolderMove {
    fn apply(&self, original: &str, expected: &str, undo: bool) -> Result<(), VaultError> {
        let mut last = self.result.lock().map_err(|_| VaultError::Unavailable)?;
        let current = last.as_ref().map_or(original, |(r, _)| r.path.as_str());
        if (current == original) == undo {
            return Err(VaultError::Conflict);
        }
        let parent = if undo {
            original.rsplit_once('/').map_or("", |(folder, _)| folder)
        } else {
            &self.destination
        };
        let mut source = last
            .as_ref()
            .map_or_else(|| expected.to_owned(), |(_, source)| source.clone());
        let moved = self
            .catalog
            .relocate(current, None, Some(parent), Some(&mut source))?;
        *last = Some((moved, source));
        drop(last);
        Ok(())
    }
}

impl BaseEdit {
    fn save_content(&self, expected: &str, data: &str) -> Result<(), VaultError> {
        if expected != data {
            return self
                .vault
                .save(self.path.clone(), expected.to_owned(), data);
        }
        // An unchanged cell still has to match the note the user opened.
        crate::storage::validate(&self.path)?;
        let _guard = self.vault.writable()?;
        if self.vault.provider.read(self.path.clone())? != expected.as_bytes() {
            return Err(VaultError::Conflict);
        }
        Ok(())
    }
}

#[uniffi::export]
impl BaseEdit {
    /// Result of the latest folder save or undo, including skipped backlinks.
    #[must_use]
    pub fn relocation(&self) -> Option<Relocation> {
        self.folder
            .as_ref()?
            .result
            .lock()
            .ok()?
            .as_ref()
            .map(|(r, _)| r.clone())
    }
    #[must_use]
    pub fn path(&self) -> String {
        self.relocation()
            .map_or_else(|| self.path.clone(), |r| r.path)
    }
    #[must_use]
    pub fn original(&self) -> String {
        self.original.clone()
    }
    #[must_use]
    pub fn source(&self) -> String {
        self.folder
            .as_ref()
            .and_then(|folder| {
                folder
                    .result
                    .lock()
                    .ok()?
                    .as_ref()
                    .map(|(_, source)| source.clone())
            })
            .unwrap_or_else(|| self.source.clone())
    }
    /// # Errors
    /// Rejects changed source bytes, a read-only grant or a failed write.
    pub fn save(&self) -> Result<(), VaultError> {
        if let Some(folder) = &self.folder {
            return folder.apply(&self.path, &self.original, false);
        }
        self.save_content(&self.original, &self.source)
    }
    /// # Errors
    /// Rejects changes since this edit, including another editor's save.
    pub fn undo(&self) -> Result<(), VaultError> {
        if let Some(folder) = &self.folder {
            return folder.apply(&self.path, &self.source, true);
        }
        self.save_content(&self.source, &self.original)
    }
}

fn cell_text<'a>(old: Option<&Value>, text: &'a str) -> &'a str {
    match old {
        Some(Value::String(initial)) if initial == text => text,
        None | Some(Value::Null | Value::String(_)) => text.trim_matches(' '),
        _ => text,
    }
}

impl ResultSet {
    fn at(&self, row: u32, column: u32) -> Option<(&BaseRow, &DisplayProperty)> {
        Some((
            self.snapshot.rows.get(usize::try_from(row).ok()?)?,
            self.view()?.order.get(usize::try_from(column).ok()?)?,
        ))
    }
    fn parse_cell(
        &self,
        row: &BaseRow,
        p: &DisplayProperty,
        text: &str,
    ) -> Result<Option<Value>, String> {
        if !self.editable(row, p) {
            return Err("This cell is read-only".into());
        }
        let old = self.value(row, p);
        let text = cell_text(old, text);
        if text.is_empty() && matches!(old, Some(Value::Null)) {
            return Ok(Some(Value::Null));
        }
        base::edited_value(old, text).map_err(|error| {
            let label = self.snapshot.definition.display_label(p);
            match old {
                Some(Value::Number(_)) => format!("{label} must be a number"),
                Some(Value::Bool(_)) => format!("{label} must be true or false"),
                _ => error.to_string(),
            }
        })
    }
}

impl BaseRequest {
    pub(super) fn property_edit(
        &self,
        row: &BaseRow,
        p: &DisplayProperty,
        expected: String,
        value: Option<&Value>,
    ) -> Result<Arc<BaseEdit>, VaultError> {
        let data = self.data().ok_or(VaultError::Unavailable)?;
        let PropertyPath::Note(parts) = &p.path else {
            return Err(VaultError::ReadOnly);
        };
        let [key] = parts.as_slice() else {
            return Err(VaultError::ReadOnly);
        };
        let path = base::path_text(&row.path);
        let vault = self.catalog.session.clone().ok_or(VaultError::ReadOnly)?;
        if !data.editable(row, p) {
            return Err(VaultError::ReadOnly);
        }
        let source =
            datalith_vault::file_ops::patch_property(&expected, key, data.value(row, p), value)
                .map_err(|_| VaultError::Conflict)?;
        Ok(Arc::new(BaseEdit {
            vault,
            path,
            folder: None,
            original: expected,
            source,
        }))
    }
}

#[uniffi::export]
impl BaseRequest {
    /// Validate input against the snapshot without touching storage.
    #[must_use]
    pub fn cell_error(&self, row: u32, column: u32, text: &str) -> Option<String> {
        let Some((data, r, p)) = self
            .data()
            .and_then(|d| d.at(row, column).map(|(r, p)| (d, r, p)))
        else {
            return Some("Cell unavailable".into());
        };
        data.parse_cell(r, p, text).err()
    }

    /// Prepare a reversible edit from the exact note text read when editing began.
    /// # Errors
    /// Rejects read-only cells, invalid input, stale properties and unsafe YAML.
    pub fn edit_cell(
        &self,
        row: u32,
        column: u32,
        expected: String,
        text: &str,
    ) -> Result<Arc<BaseEdit>, VaultError> {
        let data = self.data().ok_or(VaultError::Unavailable)?;
        let (r, p) = data.at(row, column).ok_or(VaultError::Unavailable)?;
        if !data.editable(r, p) {
            return Err(VaultError::ReadOnly);
        }
        let value = data
            .parse_cell(r, p, text)
            .map_err(|_| VaultError::Unavailable)?;
        self.property_edit(r, p, expected, value.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_text_cells_lose_outer_spaces() {
        let old = Value::String(" lu ".into());
        assert_eq!(cell_text(Some(&old), " lu "), " lu ");
        assert_eq!(cell_text(Some(&old), " en  cours "), "en  cours");
        assert_eq!(cell_text(None, "lu "), "lu");
        assert_eq!(cell_text(Some(&Value::Null), " lu"), "lu");
        assert_eq!(cell_text(Some(&Value::Bool(true)), " "), " ");
    }
}
