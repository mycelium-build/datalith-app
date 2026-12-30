//! Views and source edits on todo.txt's flat, indented lines.

mod tasks;
mod writes;
pub use tasks::*;
pub use writes::*;

#[derive(Debug)]
pub struct TaskPosition {
    pub depth: usize,
    pub has_children: bool,
    pub visible: bool,
}

/// Inputs are (source indentation, matches filter and search, collapsed).
/// A matching descendant keeps the entire path to it, up to a collapsed row.
#[must_use]
pub fn task_positions(lines: impl IntoIterator<Item = (usize, bool, bool)>) -> Vec<TaskPosition> {
    let mut positions = Vec::<TaskPosition>::new();
    let mut parents = Vec::new();
    let mut stack = Vec::<(usize, usize, bool)>::new();
    let mut hidden = Vec::new();
    for (indent, matches, collapsed) in lines {
        while stack.last().is_some_and(|(level, ..)| *level >= indent) {
            stack.pop();
        }
        let parent = stack.last().map(|&(_, index, _)| index);
        if let Some(position) = parent.and_then(|i| positions.get_mut(i)) {
            position.has_children = true;
        }
        let masked = stack.last().is_some_and(|&(_, _, folded)| folded);
        parents.push(parent);
        hidden.push(masked);
        let index = positions.len();
        positions.push(TaskPosition {
            depth: stack.len(),
            has_children: false,
            visible: matches,
        });
        stack.push((indent, index, masked || collapsed));
    }
    for (index, (parent, masked)) in parents.into_iter().zip(hidden).enumerate().rev() {
        if let Some(position) = positions.get_mut(index) {
            let matched = position.visible;
            position.visible &= !masked;
            if matched && let Some(ancestor) = parent.and_then(|i| positions.get_mut(i)) {
                ancestor.visible = true;
            }
        }
    }
    positions
}

#[must_use]
pub fn new_subtask(indent: &str, today: &str, description: &str) -> String {
    format!("{indent}{today} {description}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_keeps_a_collapsed_branch_but_hides_its_matches() {
        let positions = task_positions([
            (0, false, false),
            (2, false, true),
            (8, true, false),
            (2, false, false),
            (0, true, false),
        ]);
        assert_eq!(
            positions
                .iter()
                .map(|p| (p.depth, p.has_children, p.visible))
                .collect::<Vec<_>>(),
            [
                (0, true, true),
                (1, true, true),
                (2, false, false),
                (1, false, false),
                (0, false, true)
            ]
        );
    }
}
