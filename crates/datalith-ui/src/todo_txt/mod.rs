mod workspace;
pub use datalith_core::todo_txt::{FilterKind, SortKind, parse_date};
pub use workspace::TodoTxtWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Task(usize),
    Search,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MutationOutcome {
    pub(crate) focus: Option<FocusTarget>,
}
