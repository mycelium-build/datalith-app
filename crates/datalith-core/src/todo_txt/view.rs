use super::{FilterKind, SortKind, matches_task};
use std::cmp::Ordering;
use txtodo::Task;

/// Project the filtered tree, preserving ancestors and sorting whole root subtrees.
pub fn visible_tasks(
    flat: &[&Task],
    filter: FilterKind,
    query: &str,
    sort: Option<SortKind>,
    descending: bool,
    expanded: impl Fn(usize) -> bool,
    extra_match: impl Fn(usize) -> bool,
) -> Vec<(usize, bool)> {
    let query = query.to_lowercase();
    let filter = filter.predicate();
    let mut subtree_match = vec![false; flat.len()];
    for index in (0..flat.len()).rev() {
        let Some(task) = flat.get(index) else {
            continue;
        };
        let own_match = filter.as_ref().is_none_or(|predicate| predicate(task))
            && extra_match(index)
            && (query.is_empty() || matches_task(task, &query));
        let child_match = ((index.saturating_add(1))..flat.len())
            .take_while(|&child| {
                flat.get(child)
                    .is_some_and(|child_task| child_task.indent_level > task.indent_level)
            })
            .any(|child| subtree_match.get(child).copied().unwrap_or(false));
        if let Some(cell) = subtree_match.get_mut(index) {
            *cell = own_match || child_match;
        }
    }
    let mut visible = Vec::new();
    let mut collapsed_depth = None;
    for (index, task) in flat.iter().enumerate() {
        if let Some(depth) = collapsed_depth {
            if task.indent_level > depth {
                continue;
            }
            collapsed_depth = None;
        }
        if !subtree_match.get(index).copied().unwrap_or(false) {
            continue;
        }
        visible.push(index);
        if !task.subtasks.is_empty() && !expanded(index) {
            collapsed_depth = Some(task.indent_level);
        }
    }
    if let Some(sort) = sort {
        let sorter = sort.sorter(descending);
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for &index in &visible {
            let Some(task) = flat.get(index) else {
                continue;
            };
            if task.indent_level == 0 {
                groups.push((index, vec![index]));
            } else if let Some((_, group)) = groups.last_mut() {
                group.push(index);
            }
        }
        groups.sort_by(|(a, _), (b, _)| {
            let Some(left) = flat.get(*a) else {
                return Ordering::Equal;
            };
            let Some(right) = flat.get(*b) else {
                return Ordering::Equal;
            };
            sorter(left, right)
        });
        visible = groups.into_iter().flat_map(|(_, group)| group).collect();
    }
    visible
        .into_iter()
        .map(|index| {
            (
                index,
                flat.get(index)
                    .is_some_and(|task| !task.subtasks.is_empty() && expanded(index)),
            )
        })
        .collect()
}
