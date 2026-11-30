use crate::{FfiError, Result, Vault};
use datalith_core::{
    base::BaseDefinition,
    expr::{CmpOp, Expr, FileField, LogicOp, PropertyRef},
    filter::{Filter, PropertyPath},
};
use datalith_vault::source;
use serde_json::Value;
use std::path::Path;

// A conjunction may narrow an enclosing folder. An alternative only determines a
// destination if every branch implies the same folder.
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

#[uniffi::export]
impl Vault {
    pub fn create_card(
        &self,
        base: &str,
        view: &str,
        property: &str,
        value_json: &str,
        title: &str,
    ) -> Result<String> {
        let title = title.trim();
        if title.is_empty()
            || title.starts_with('.')
            || title.contains(['/', '\\'])
            || title.chars().any(char::is_control)
        {
            return Err(FfiError::from_error(
                "Enter a note title without path separators",
            ));
        }
        let definition = BaseDefinition::parse(&self.read(base)?).map_err(FfiError::from_error)?;
        let view = definition
            .views
            .iter()
            .find(|v| v.name == view)
            .ok_or_else(|| FfiError::from_error("The board has changed"))?;
        let key = view
            .as_kanban()
            .and_then(|k| match &k.group.property.path {
                PropertyPath::Note(keys)
                    if keys.len() == 1 && property == k.group.property.source =>
                {
                    keys.first()
                }
                _ => None,
            })
            .ok_or_else(|| FfiError::from_error("The group property cannot be written"))?;
        let folder = narrower(
            filter_folder(&definition.filters),
            filter_folder(&view.filters),
        )
        .unwrap_or_else(|| base.rsplit_once('/').map_or("", |(parent, _)| parent));
        let folder = self.path(folder)?;
        let value: Value = serde_json::from_str(value_json).map_err(FfiError::from_error)?;
        let mut fields = serde_json::Map::new();
        if key != "title" {
            fields.insert("title".into(), Value::from(title));
        }
        if !value.is_null() {
            fields.insert(key.clone(), value);
        }
        let yaml = yaml_serde::to_string(&fields).map_err(FfiError::from_error)?;
        let content = format!("---\n{yaml}---\n");
        let path = folder.join(format!("{title}.md"));
        source::save_version(&path, None, content.as_bytes()).map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path.clone()]);
        Ok(self.relative(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
