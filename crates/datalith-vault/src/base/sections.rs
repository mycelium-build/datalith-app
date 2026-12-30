//! Temporary view options on an existing snapshot. Never rerun the catalog query.
use super::{
    BaseItem, BaseRow, BaseSnapshot, DisplayProperty, PropertyPath, cell_display_text,
    format_scalar_text, snapshot_group_key_label, wikilink_parts,
};
use crate::search::names::folded;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub enum BaseGrouping {
    #[default]
    File,
    Ungrouped,
    Column {
        index: u32,
    },
}

#[derive(Default)]
pub struct BaseRowOptions {
    pub query: String,
    pub filters: HashMap<u32, String>,
    pub sort: Option<u32>,
    pub descending: bool,
    pub group: BaseGrouping,
}

#[derive(Default)]
pub struct BaseSectionRows {
    pub label: Option<String>,
    pub indices: Vec<u32>,
    /// Original group for board drops and precomputed summaries.
    pub group: Option<u32>,
    pub summaries: bool,
}

impl BaseSnapshot {
    fn column(&self, index: u32) -> Option<&DisplayProperty> {
        self.definition
            .views
            .get(self.view_index)?
            .order
            .get(usize::try_from(index).ok()?)
    }

    /// Editable snapshots retain the authored types alongside the SQL projections.
    #[must_use]
    pub fn cell_value<'a>(
        &'a self,
        row: &'a BaseRow,
        property: &DisplayProperty,
    ) -> Option<&'a Value> {
        if let PropertyPath::Note(parts) = &property.path
            && let Some(properties) = self.projection_value(row, "file.properties")
        {
            return parts.iter().try_fold(properties, |v, key| v.get(key));
        }
        self.projection_value(row, &property.source)
    }

    fn text(&self, row: &BaseRow, p: &DisplayProperty) -> String {
        match self.cell_value(row, p) {
            Some(val @ Value::Bool(_)) => val.to_string(),
            Some(val) if let Some((label, _)) = wikilink_parts(val) => label,
            _ => cell_display_text(self, row, p),
        }
    }

    fn choices(&self, row: &BaseRow, p: &DisplayProperty) -> Vec<String> {
        match self.cell_value(row, p) {
            Some(Value::Array(items)) if !items.is_empty() => {
                items.iter().map(format_scalar_text).collect()
            }
            _ => vec![self.text(row, p)],
        }
    }

    #[must_use]
    pub fn filter_choices(&self, column: u32) -> Vec<String> {
        let Some(p) = self.column(column) else {
            return Vec::new();
        };
        self.rows
            .iter()
            .flat_map(|row| self.choices(row, p))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Keep row identity, including when a filter empties a board column.
    #[must_use]
    pub fn sections(&self, options: &BaseRowOptions) -> Vec<BaseSectionRows> {
        let Some(view) = self.definition.views.get(self.view_index) else {
            return Vec::new();
        };
        let query = folded(&options.query);
        let visible = |row: &BaseRow| {
            options.filters.iter().all(|(index, wanted)| {
                self.column(*index)
                    .is_some_and(|p| self.choices(row, p).contains(wanted))
            }) && (query.is_empty()
                || folded(&row.path.to_string_lossy()).contains(&query)
                || view
                    .order
                    .iter()
                    .any(|p| folded(&self.text(row, p)).contains(&query)))
        };
        let mut sections = Vec::new();
        if options.group == BaseGrouping::File {
            let mut start = 0usize;
            for item in &self.items {
                if let BaseItem::Header {
                    label,
                    count,
                    ordinal,
                } = item
                {
                    let end = start.saturating_add(*count);
                    let mut section = self.section(start..end, options, &visible);
                    section.label = Some(label.clone());
                    section.group = u32::try_from(*ordinal).ok();
                    sections.push(section);
                    start = end;
                }
            }
            if !sections.is_empty() {
                return sections;
            }
        }
        let section = self.section(0..self.rows.len(), options, &visible);
        let BaseGrouping::Column { index } = options.group else {
            return vec![section];
        };
        let Some(p) = self.column(index) else {
            return vec![section];
        };
        let mut groups = HashMap::new();
        for index in section.indices {
            let Some(row) = self.rows.get(usize::try_from(index).unwrap_or_default()) else {
                continue;
            };
            let key = self
                .projection_value(row, &p.source)
                .unwrap_or(&Value::Null);
            let label = snapshot_group_key_label(Some(key));
            groups
                .entry(label)
                .or_insert_with(|| (key, Vec::new()))
                .1
                .push(index);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by(|(a, (left, _)), (b, (right, _))| {
            (a == "Empty")
                .cmp(&(b == "Empty"))
                .then_with(|| compare(left, right))
                .then_with(|| a.cmp(b))
        });
        groups
            .into_iter()
            .map(|(label, (_, indices))| BaseSectionRows {
                label: Some(label),
                indices,
                ..BaseSectionRows::default()
            })
            .collect()
    }

    fn section(
        &self,
        range: std::ops::Range<usize>,
        options: &BaseRowOptions,
        visible: &impl Fn(&BaseRow) -> bool,
    ) -> BaseSectionRows {
        let count = range.len();
        let mut rows: Vec<_> = range
            .filter_map(|index| {
                let row = self.rows.get(index)?;
                visible(row).then_some((u32::try_from(index).ok()?, row))
            })
            .collect();
        if let Some(p) = options.sort.and_then(|i| self.column(i)) {
            let key = |row| {
                self.projection_value(row, &p.source)
                    .unwrap_or(&Value::Null)
            };
            rows.sort_by(|(_, a), (_, b)| {
                let order = compare(key(a), key(b));
                let order = if options.descending {
                    order.reverse()
                } else {
                    order
                };
                order.then_with(|| a.path.cmp(&b.path))
            });
        } else if options.descending {
            rows.reverse();
        }
        BaseSectionRows {
            summaries: options.group == BaseGrouping::File && rows.len() == count,
            indices: rows.into_iter().map(|(index, _)| index).collect(),
            ..BaseSectionRows::default()
        }
    }
}

// As in the catalog SQL, NULL precedes numbers, then text. JSON collections sort as text.
fn compare(a: &Value, b: &Value) -> Ordering {
    let number = |x: &Value| {
        x.as_f64()
            .or_else(|| x.as_bool().map(|b| f64::from(u8::from(b))))
    };
    match (number(a), number(b)) {
        _ if a.is_null() || b.is_null() => b.is_null().cmp(&a.is_null()),
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ if a.is_string() && b.is_string() => a.as_str().cmp(&b.as_str()),
        _ => {
            let text = |x: &Value| x.as_str().map_or_else(|| x.to_string(), str::to_owned);
            text(a).cmp(&text(b))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        VaultCatalog,
        base::{BaseRow, build_group_items},
    };
    use serde_json::json;

    #[test]
    fn list_members_are_choices_and_filters_but_a_single_group_key() {
        let definition = VaultCatalog::parse_base("views:\n  - type: table\n    name: Tasks\n    order: [tags, score, status]\n    groupBy:\n      property: status\n      direction: ASC").unwrap();
        let projection_index = ["tags", "score", "status"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name.to_owned(), i))
            .collect();
        let rows: Vec<_> = [
            ("École.md", json!(["a", "b"]), json!(10), json!("A")),
            ("Bee.md", json!(["b"]), json!(2), json!("A")),
            ("Empty.md", json!([]), json!(1), json!("B")),
            ("Exact.md", json!("ab"), json!(3), json!("B")),
            ("Null.md", Value::Null, json!(4), Value::Null),
        ]
        .into_iter()
        .map(|(path, tags, score, status)| BaseRow {
            path: path.into(),
            values: vec![tags, score, status],
            links: vec![],
            class_hits: vec![],
            image: None,
        })
        .collect();
        let snapshot = BaseSnapshot {
            id: 1,
            definition,
            view_index: 0,
            items: build_group_items(&rows, &projection_index, Some(&"status".into())),
            total: rows.len(),
            rows,
            projection_index,
            list_items: vec![],
            summaries: vec![],
            group_summaries: HashMap::new(),
            omitted: 0,
        };
        assert_eq!(snapshot.filter_choices(0), ["", "a", "ab", "b"]);
        for (filters, query, sort, descending, expected) in [
            (vec![(0, "b")], "", Some(1), false, vec![1, 0]),
            (vec![(0, "b"), (2, "A")], "ecole", None, false, vec![0]),
            (vec![(0, "a")], "", None, false, vec![0]),
            (vec![(0, "")], "", None, false, vec![2, 4]),
            (vec![], "", Some(1), true, vec![0, 4, 3, 1, 2]),
            (vec![], "", None, true, vec![4, 3, 2, 1, 0]),
        ] {
            let options = BaseRowOptions {
                filters: filters
                    .into_iter()
                    .map(|(i, v)| (i, v.to_owned()))
                    .collect(),
                query: query.into(),
                sort,
                descending,
                group: BaseGrouping::Ungrouped,
            };
            let sections = snapshot.sections(&options);
            assert_eq!(sections[0].indices, expected);
            assert_eq!(sections[0].group, None);
            assert!(!sections[0].summaries);
        }
        let mut options = BaseRowOptions {
            filters: HashMap::from([(0, "b".into())]),
            ..BaseRowOptions::default()
        };
        let sections = snapshot.sections(&options);
        assert_eq!(
            sections
                .iter()
                .map(|s| (&s.indices, s.group, s.summaries))
                .collect::<Vec<_>>(),
            [
                (&vec![0, 1], Some(0), true),
                (&vec![], Some(1), false),
                (&vec![], Some(2), false)
            ]
        );
        options.filters.clear();
        options.group = BaseGrouping::Column { index: 0 };
        let sections = snapshot.sections(&options);
        assert_eq!(sections.iter().flat_map(|s| s.indices.iter()).count(), 5);
        assert!(
            sections
                .iter()
                .any(|s| s.label.as_deref() == Some("a, b") && s.indices == [0])
        );
        assert_eq!(sections.last().unwrap().label.as_deref(), Some("Empty"));
    }
}
