use super::{
    BaseEdit, BaseRequest, BaseRow, BaseValueType, BaseView, Destination, DisplayProperty,
    FileKind, PropertyPath, ResultSet, Value, base, value_parts,
};
use crate::VaultError;
use datalith_core::base::{CardBodyHeight, CardImageFit};
use std::{path::Path, sync::Arc};

#[derive(Debug, uniffi::Record)]
pub struct BaseCardLayout {
    pub image_property: Option<String>,
    pub contain: bool,
    pub aspect_ratio: f32,
    pub width: f32,
    pub body_height: Option<f32>,
}

#[derive(Debug, uniffi::Record)]
pub struct BoardColumn {
    pub property: String,
    pub value_type: BaseValueType,
    pub raw: String,
    pub folder: Option<String>,
    pub move_reason: Option<String>,
    pub create_reason: Option<String>,
}

pub(super) struct Target {
    value: Value,
    ambiguous: bool,
}

impl ResultSet {
    pub(super) fn image(&self, view: &BaseView, row: &BaseRow, path: &str) -> Option<Destination> {
        let image = view
            .as_cards()
            .and_then(|v| v.image.as_ref())
            .or_else(|| view.as_kanban().and_then(|v| v.image.as_ref()))?;
        let target = base::normalize_card_image_target(self.value(row, image)?.as_str()?);
        if target.is_empty() {
            return None;
        }
        if target.starts_with("https://") || target.starts_with("http://") {
            return Some(Destination::External { url: target });
        }
        let local = self
            .paths
            .resolve(path, &target)
            .filter(|p| FileKind::for_path(Path::new(p)) == Some(FileKind::Image));
        Some(
            local.map_or(Destination::Missing { target }, |path| Destination::Local {
                path,
            }),
        )
    }

    pub(super) fn targets(&self) -> Vec<Target> {
        let Some(view) = self.view() else {
            return vec![];
        };
        let Some(board) = view.as_kanban() else {
            return vec![];
        };
        let property = &board.group.property;
        base::build_columns(&self.snapshot, view)
            .into_iter()
            .map(|column| {
                // SQL can merge true and 1, or two values with the same rounded label.
                let mut values = column
                    .rows
                    .iter()
                    .filter_map(|i| self.snapshot.rows.get(*i))
                    .map(|row| self.value(row, property).unwrap_or(&Value::Null));
                let value = values.next().cloned().unwrap_or(column.raw);
                let ambiguous = values.any(|v| v != &value);
                Target { value, ambiguous }
            })
            .collect()
    }
    fn target(&self, column: u32) -> Option<(&DisplayProperty, &Target)> {
        let group = &self.view()?.as_kanban()?.group.property;
        Some((group, self.board.get(usize::try_from(column).ok()?)?))
    }
    fn reason(&self, column: u32) -> Option<String> {
        let Some((p, target)) = self.target(column) else {
            return Some("Column unavailable".into());
        };
        if !self.writable {
            return Some("This vault is read-only".into());
        }
        if target.ambiguous {
            return Some("This column contains different values".into());
        }
        match &p.path {
            PropertyPath::File(_) if p.source == "file.folder" => None,
            PropertyPath::File(_) => Some("File properties are read-only".into()),
            PropertyPath::Formula(_) => Some("Formula values are calculated".into()),
            PropertyPath::Note(parts)
                if parts.len() != 1
                    || matches!(target.value, Value::Array(_) | Value::Object(_)) =>
            {
                Some("This column needs a structured property".into())
            }
            PropertyPath::Note(_) => None,
        }
    }
}

#[uniffi::export]
impl BaseRequest {
    #[must_use]
    pub fn card_layout(&self) -> Option<BaseCardLayout> {
        let view = self.data()?.view()?;
        if let Some(cards) = view.as_cards() {
            return Some(BaseCardLayout {
                image_property: cards.image.as_ref().map(|p| p.source.clone()),
                contain: cards.image_fit == CardImageFit::Contain,
                aspect_ratio: cards.image_aspect_ratio,
                width: cards.card_size,
                body_height: match cards.body_height {
                    CardBodyHeight::Auto => None,
                    CardBodyHeight::Fixed(h) => Some(h),
                },
            });
        }
        let board = view.as_kanban()?;
        Some(BaseCardLayout {
            image_property: board.image.as_ref().map(|p| p.source.clone()),
            contain: board.image_fit == CardImageFit::Contain,
            aspect_ratio: board.image_aspect_ratio,
            width: board.column_width,
            body_height: None,
        })
    }

    /// The column index is the group's absolute index in the board.
    #[must_use]
    pub fn board_column(&self, column: u32) -> Option<BoardColumn> {
        let data = self.data()?;
        let (property, target) = data.target(column)?;
        let (value_type, raw) = value_parts(&target.value);
        Some(BoardColumn {
            folder: base::is_folder_group(data.view()?).then(|| raw.clone()),
            property: property.source.clone(),
            value_type,
            raw,
            move_reason: data.reason(column),
            create_reason: data.reason(column),
        })
    }

    #[must_use]
    pub fn move_card_error(&self, row: u32, column: u32) -> Option<String> {
        let Some(data) = self.data() else {
            return Some("Board unavailable".into());
        };
        if let Some(reason) = data.reason(column) {
            return Some(reason);
        }
        let Some((property, target)) = data.target(column) else {
            return Some("Column unavailable".into());
        };
        let Some(item) = usize::try_from(row)
            .ok()
            .and_then(|i| data.snapshot.rows.get(i))
        else {
            return Some("Card unavailable".into());
        };
        if property.source != "file.folder" && !data.editable(item, property) {
            return Some("This card has no editable group property".into());
        }
        if data.value(item, property).unwrap_or(&Value::Null) == &target.value {
            return Some("Already in this column".into());
        }
        None
    }

    /// Prepare a guarded property change or folder relocation.
    /// # Errors
    /// Rejects unavailable, read-only or ambiguous moves and stale source values.
    pub fn move_card(
        &self,
        row: u32,
        column: u32,
        expected: String,
    ) -> Result<Arc<BaseEdit>, VaultError> {
        if self.move_card_error(row, column).is_some() {
            return Err(VaultError::ReadOnly);
        }
        let data = self.data().ok_or(VaultError::Unavailable)?;
        let (property, target) = data.target(column).ok_or(VaultError::Unavailable)?;
        let item = data
            .snapshot
            .rows
            .get(usize::try_from(row).map_err(|_| VaultError::Unavailable)?)
            .ok_or(VaultError::Unavailable)?;
        if property.source == "file.folder" {
            return Ok(Arc::new(BaseEdit {
                vault: self.catalog.session.clone().ok_or(VaultError::ReadOnly)?,
                path: base::path_text(&item.path),
                original: expected.clone(),
                source: expected,
                folder: Some(super::edit::FolderMove {
                    catalog: self.catalog.clone(),
                    destination: target.value.as_str().unwrap_or_default().into(),
                    result: std::sync::Mutex::default(),
                }),
            }));
        }
        self.property_edit(
            item,
            property,
            expected,
            (!target.value.is_null()).then_some(&target.value),
        )
    }

    /// # Errors
    /// Rejects a missing folder or unsafe target. Create the initialized note exclusively.
    pub fn create_card(&self, column: u32) -> Result<String, VaultError> {
        let data = self.data().ok_or(VaultError::Unavailable)?;
        if data.reason(column).is_some() {
            return Err(VaultError::ReadOnly);
        }
        let (property, target) = data.target(column).ok_or(VaultError::Unavailable)?;
        let vault = self.catalog.session.as_ref().ok_or(VaultError::ReadOnly)?;
        let (parent, body) = match &property.path {
            PropertyPath::File(_) if property.source == "file.folder" => {
                (target.value.as_str().unwrap_or_default(), String::new())
            }
            PropertyPath::Note(parts) => {
                let key = parts.first().ok_or(VaultError::Unavailable)?;
                let body = datalith_vault::file_ops::patch_property(
                    "",
                    key,
                    None,
                    (!target.value.is_null()).then_some(&target.value),
                )
                .map_err(|_| VaultError::Unavailable)?;
                let view = data.view().ok_or(VaultError::Unavailable)?;
                (
                    data.snapshot
                        .definition
                        .card_folder(view)
                        .unwrap_or_default(),
                    body,
                )
            }
            _ => return Err(VaultError::ReadOnly),
        };
        let path = Path::new(parent).join("New Note.md");
        vault.create_available(path.to_str().ok_or(VaultError::Unavailable)?, &body, false)
    }
}
