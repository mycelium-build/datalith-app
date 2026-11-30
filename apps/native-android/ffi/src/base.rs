use crate::{FfiError, Result, Vault};
use datalith_core::{
    base::{BaseDefinition, DisplayProperty, TableRowHeight, ViewType},
    filter::{PropertyPath, parse_property},
    todo_txt::parse_date,
};
use datalith_vault::{
    base::{
        BaseItem, BaseRow, BaseSnapshot, CardImage, SummaryDisplay, file_name, format_scalar_text,
        load_snapshot,
    },
    file_ops, source,
};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug, uniffi::Enum)]
pub enum BaseLayout {
    Table,
    List,
    Cards,
    Kanban,
    Graph,
}

#[derive(uniffi::Record)]
pub struct BaseViewInfo {
    pub name: String,
    pub layout: BaseLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum CellType {
    Text,
    Number,
    Date,
    Boolean,
    List,
    Link,
    Computed,
    /// A kanban destination, retaining the group's original YAML type.
    GroupValue,
}

#[derive(uniffi::Record)]
pub struct BaseColumn {
    pub key: String,
    pub label: String,
}

/// Strings edit literally. Other YAML values retain their type through their JSON representation.
#[derive(uniffi::Record)]
pub struct BaseListItem {
    pub text: String,
    pub json: bool,
}

#[derive(uniffi::Record)]
pub struct BaseCell {
    pub kind: CellType,
    pub editable: bool,
    pub text: String,
    pub items: Vec<BaseListItem>,
}

#[derive(uniffi::Record)]
pub struct ViewRow {
    pub path: String,
    pub cells: Vec<BaseCell>,
    pub cover: Option<String>,
    pub movable: bool,
}

#[derive(uniffi::Record)]
pub struct BaseAggregate {
    pub key: String,
    pub label: String,
    pub operation: String,
    pub value: String,
}

#[derive(uniffi::Record)]
pub struct BaseGroup {
    pub heading: Option<String>,
    pub count: u64,
    pub value_json: String,
    pub aggregates: Vec<BaseAggregate>,
    pub rows: Vec<ViewRow>,
}

#[derive(uniffi::Record)]
pub struct BasePage {
    pub columns: Vec<BaseColumn>,
    pub groups: Vec<BaseGroup>,
    pub footer: Vec<BaseAggregate>,
    pub minimum_row_dp: i32,
    pub group_property: Option<String>,
}

fn aggregates(summary: &[SummaryDisplay]) -> Vec<BaseAggregate> {
    summary
        .iter()
        .map(|s| BaseAggregate {
            key: s.source.clone(),
            label: s.label.clone(),
            operation: s.title.clone(),
            value: s.text.clone(),
        })
        .collect()
}

fn property_value<'a>(
    snapshot: &'a BaseSnapshot,
    row: &'a BaseRow,
    p: &DisplayProperty,
) -> &'a Value {
    let metadata = snapshot.projection_value(row, "file.properties");
    let stored = match &p.path {
        PropertyPath::Note(keys) => {
            metadata.and_then(|m| keys.iter().try_fold(m, |v, key| v.get(key)))
        }
        _ => None,
    };
    stored
        .or_else(|| snapshot.projection_value(row, &p.source))
        .unwrap_or(&Value::Null)
}

fn typed_cell(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    p: &DisplayProperty,
    writable: bool,
) -> BaseCell {
    let value = property_value(snapshot, row, p);
    let links = matches!(
        p.source.as_str(),
        "file.links" | "file.backlinks" | "file.embeds"
    );
    let kind = if matches!(p.path, PropertyPath::Formula(_)) {
        CellType::Computed
    } else if links {
        CellType::Link
    } else {
        match value {
            Value::Bool(_) => CellType::Boolean,
            Value::Number(_) => CellType::Number,
            Value::Array(_) => CellType::List,
            Value::Object(_) => CellType::Computed,
            Value::String(s) if parse_date(s).is_some() => CellType::Date,
            Value::String(s) if s.starts_with("[[") && s.ends_with("]]") => CellType::Link,
            _ => CellType::Text,
        }
    };
    let items = value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|value| BaseListItem {
                    text: value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_owned),
                    json: !value.is_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    let text = if p.source == "file.name" {
        file_name(&row.path).unwrap_or_default().into()
    } else if links {
        value
            .as_str()
            .unwrap_or_default()
            .split(", ")
            .filter_map(|s| file_name(s.as_ref()))
            .collect::<Vec<_>>()
            .join(", ")
    } else if value.is_number() && kind != CellType::Computed {
        value.to_string()
    } else {
        format_scalar_text(value)
    };
    BaseCell {
        kind,
        editable: writable
            && kind != CellType::Computed
            && matches!(&p.path, PropertyPath::Note(keys) if keys.len()==1),
        text,
        items,
    }
}

#[uniffi::export]
impl Vault {
    pub fn open_base(&self, path: &str) -> Result<Vec<BaseViewInfo>> {
        let def = BaseDefinition::parse(&self.read(path)?).map_err(FfiError::from_error)?;
        Ok(def
            .views
            .into_iter()
            .map(|v| BaseViewInfo {
                name: v.name,
                layout: match v.view_type {
                    ViewType::Table => BaseLayout::Table,
                    ViewType::List => BaseLayout::List,
                    ViewType::Cards => BaseLayout::Cards,
                    ViewType::Graph => BaseLayout::Graph,
                    ViewType::Kanban => BaseLayout::Kanban,
                },
            })
            .collect())
    }

    pub fn query_view(&self, path: &str, view: &str) -> Result<BasePage> {
        let def = BaseDefinition::parse(&self.read(path)?).map_err(FfiError::from_error)?;
        let snap = pollster::block_on(load_snapshot(
            def,
            Some(view),
            self.catalog.clone(),
            &["file.properties"],
        ))
        .map_err(FfiError::from_error)?;
        let view = &snap.definition.views[snap.view_index];
        let fallback = DisplayProperty {
            source: "file.name".into(),
            path: parse_property("file.name").map_err(FfiError::from_error)?,
        };
        let name_index = view
            .order
            .iter()
            .position(|p| matches!(p.source.as_str(), "title" | "file.name" | "note.title"));
        let mut order = vec![name_index.map_or(&fallback, |i| &view.order[i])];
        order.extend(
            view.order
                .iter()
                .enumerate()
                .filter_map(|(i, p)| (Some(i) != name_index).then_some(p)),
        );
        let columns = order
            .iter()
            .map(|p| BaseColumn {
                key: p.source.clone(),
                label: snap.definition.display_label(p).into_owned(),
            })
            .collect();
        let group_property = view.as_kanban().and_then(|config| {
            let property = &config.group.property;
            matches!(&property.path, PropertyPath::Note(keys) if keys.len() == 1)
                .then(|| property.source.clone())
        });
        let mut groups = Vec::new();
        for item in &snap.items {
            match item {
                BaseItem::Header { label, count, .. } => groups.push(BaseGroup {
                    heading: Some(label.clone()),
                    value_json: Value::Null.to_string(),
                    count: *count as u64,
                    aggregates: aggregates(snap.group_summaries_for(label)),
                    rows: vec![],
                }),
                BaseItem::Row { index, .. } => {
                    if groups.is_empty() {
                        groups.push(BaseGroup {
                            heading: None,
                            value_json: Value::Null.to_string(),
                            count: snap.rows.len() as u64,
                            aggregates: vec![],
                            rows: vec![],
                        });
                    }
                    let row = &snap.rows[*index];
                    let writable = self.catalog.has_yaml_frontmatter(&row.path)
                        && !source::is_read_only(&self.catalog.root().join(&row.path));
                    let cover = row.image.as_ref().map(|image| match image {
                        CardImage::Local(p) => self.relative(p),
                        CardImage::External(url) => url.clone(),
                    });
                    if let Some(group) = groups.last_mut() {
                        if group.rows.is_empty()
                            && let Some(config) = view.as_kanban()
                        {
                            group.value_json =
                                property_value(&snap, row, &config.group.property).to_string();
                        }
                        group.rows.push(ViewRow {
                            movable: writable && group_property.is_some(),
                            path: crate::name(&row.path),
                            cells: order
                                .iter()
                                .map(|p| typed_cell(&snap, row, p, writable))
                                .collect(),
                            cover,
                        });
                    }
                }
            }
        }
        let minimum_row_dp = match view.as_table().map(|t| t.row_height) {
            Some(TableRowHeight::Tall) => 64,
            Some(TableRowHeight::ExtraTall) => 88,
            _ => 44,
        };
        Ok(BasePage {
            columns,
            groups,
            footer: aggregates(&snap.summaries),
            minimum_row_dp,
            group_property,
        })
    }

    pub fn set_cell(
        &self,
        note: &str,
        key: &str,
        kind: CellType,
        text: &str,
        items: Vec<BaseListItem>,
    ) -> Result<()> {
        let path = self.path(note)?;
        let readonly = || FfiError::from_error("This cell is read only");
        let PropertyPath::Note(keys) = parse_property(key).map_err(FfiError::from_error)? else {
            return Err(readonly());
        };
        if keys.len() != 1 || !self.catalog.has_yaml_frontmatter(&path) {
            return Err(readonly());
        }
        let value = match kind {
            CellType::Computed => return Err(readonly()),
            CellType::GroupValue => serde_json::from_str(text).map_err(FfiError::from_error)?,
            CellType::Number => {
                let text = text.trim();
                text.parse::<i64>()
                    .map(Value::from)
                    .ok()
                    .or_else(|| {
                        text.parse::<f64>()
                            .ok()
                            .and_then(serde_json::Number::from_f64)
                            .map(Value::Number)
                    })
                    .ok_or_else(|| FfiError::from_error("Enter a valid number"))?
            }
            CellType::Date if parse_date(text).is_none() => {
                return Err(FfiError::from_error("Choose a valid date"));
            }
            CellType::Boolean => Value::Bool(
                text.parse()
                    .map_err(|_| FfiError::from_error("Choose true or false"))?,
            ),
            CellType::List => Value::Array(
                items
                    .into_iter()
                    .map(|item| {
                        if item.json {
                            serde_json::from_str(&item.text)
                                .map_err(|_| FfiError::from_error("Enter a valid list item"))
                        } else {
                            Ok(Value::String(item.text))
                        }
                    })
                    .collect::<Result<Vec<Value>>>()?,
            ),
            _ => Value::from(text),
        };
        file_ops::update_frontmatter(&path, &keys[0], (!value.is_null()).then_some(&value))
            .map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
}
