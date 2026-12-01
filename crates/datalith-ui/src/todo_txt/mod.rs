mod filter;
mod sort;
mod workspace;

pub use filter::FilterKind;
pub use sort::SortKind;
pub use workspace::{TaskDeletion, TodoTxtWorkspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Task(usize),
    Search,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MutationOutcome {
    pub(crate) focus: Option<FocusTarget>,
}

#[must_use]
pub fn parse_date(value: &str) -> Option<time::Date> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    time::Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()
}

fn today_string() -> String {
    time::OffsetDateTime::now_utc().date().to_string()
}

/// The words of a task's text without its `@contexts` and `+projects`, which
/// a touch screen shows as tags of their own.
#[must_use]
pub fn title_without_tags(description: &str) -> String {
    description
        .split_whitespace()
        .filter(|word| !is_tag(word))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn tags(description: &str) -> impl Iterator<Item = &str> {
    description.split_whitespace().filter(|word| is_tag(word))
}

fn is_tag(word: &str) -> bool {
    word.len() > 1 && (word.starts_with('@') || word.starts_with('+'))
}

fn matches_task(task: &txtodo::Task, query: &str) -> bool {
    // A whole tag matches its tag only: `@home` is not `@homework`.
    if !query.contains(char::is_whitespace) && is_tag(query) {
        return tags(&task.description).any(|tag| tag.to_lowercase() == query);
    }
    task.description.to_lowercase().contains(query)
        || task
            .priority
            .as_ref()
            .is_some_and(|p| p.to_string().to_lowercase().contains(query))
        || task
            .creation_date
            .is_some_and(|d| d.to_string().to_lowercase().contains(query))
        || task
            .projects
            .iter()
            .any(|p| p.to_lowercase().contains(query))
        || task
            .contexts
            .iter()
            .any(|c| c.to_lowercase().contains(query))
        || task.extensions.iter().any(|(k, v)| {
            k.to_lowercase().contains(query) || v.to_string().to_lowercase().contains(query)
        })
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn parse_valid_date() {
        assert!(parse_date("2024-01-15").is_some());
    }

    #[test]
    fn a_title_leaves_its_tags_to_the_tags() {
        assert_eq!(
            title_without_tags("Call mom @phone +family tonight"),
            "Call mom tonight"
        );
        assert_eq!(title_without_tags("1 + 1 @ home"), "1 + 1 @ home");
    }

    #[test]
    fn a_tag_query_matches_the_whole_tag() {
        let parser = txtodo::TodoTxtParser::new();
        let home = parser.parse_line("Fix sink @home +house").unwrap();
        let work = parser.parse_line("Write report @homework").unwrap();
        assert!(matches_task(&home, "@home"));
        assert!(!matches_task(&work, "@home"));
        assert!(matches_task(&home, "+house"));
        let tagged = parser.parse_line("Read +datalith-docs @mobile.qa").unwrap();
        assert_eq!(
            tags(&tagged.description).collect::<Vec<_>>(),
            ["+datalith-docs", "@mobile.qa"]
        );
        assert!(matches_task(&tagged, "+datalith-docs"));
        assert!(!matches_task(&tagged, "+datalith"));
        assert!(matches_task(&work, "report"));
        assert!(matches_task(&home, "sink"));
    }

    #[test]
    fn parse_invalid_date() {
        assert!(parse_date("not-a-date").is_none());
    }
}
