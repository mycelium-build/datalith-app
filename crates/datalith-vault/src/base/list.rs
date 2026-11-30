use super::{BaseItem, SummaryDisplay};
use std::collections::HashMap;

/// One line of the list view: a group header, a row, or a Summary pseudo-row.
#[derive(Clone, Debug)]
pub enum ListItem {
    Header { label: String, ordinal: usize },
    Row { index: usize, ordinal: usize },
    Summary { group: Option<String> },
}

pub(super) fn list_items(
    items: &[BaseItem],
    whole_set: &[SummaryDisplay],
    group_summaries: &HashMap<String, Vec<SummaryDisplay>>,
    grouped: bool,
) -> Vec<ListItem> {
    let mut result = Vec::with_capacity(items.len());
    if !grouped && !whole_set.is_empty() {
        result.push(ListItem::Summary { group: None });
    }
    for item in items {
        match item {
            BaseItem::Header { label, ordinal, .. } => {
                let has_entries = group_summaries
                    .get(label)
                    .is_some_and(|entries| !entries.is_empty());
                result.push(ListItem::Header {
                    label: label.clone(),
                    ordinal: *ordinal,
                });
                if has_entries {
                    result.push(ListItem::Summary {
                        group: Some(label.clone()),
                    });
                }
            }
            BaseItem::Row { index, ordinal } => result.push(ListItem::Row {
                index: *index,
                ordinal: *ordinal,
            }),
        }
    }
    result
}
