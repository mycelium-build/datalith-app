use txtodo::{SortDirection, TaskSorter, TaskSorts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKind {
    Priority,
    DateCreated,
    Description,
    Project,
    Context,
}

impl SortKind {
    pub const ALL: &[Self] = &[
        Self::Priority,
        Self::DateCreated,
        Self::Description,
        Self::Project,
        Self::Context,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Priority => "Priority",
            Self::DateCreated => "Date",
            Self::Description => "Description",
            Self::Project => "Project",
            Self::Context => "Context",
        }
    }

    #[must_use]
    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    pub(super) fn sorter(self, descending: bool) -> TaskSorter {
        let direction = if descending {
            SortDirection::Desc
        } else {
            SortDirection::Asc
        };
        match self {
            Self::Priority => TaskSorts::by_priority(direction),
            Self::DateCreated => TaskSorts::by_date_created(direction),
            Self::Description => TaskSorts::by_description(direction),
            Self::Project => TaskSorts::by_project(direction),
            Self::Context => TaskSorts::by_context(direction),
        }
    }
}
