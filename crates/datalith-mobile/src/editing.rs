//! Native editors use UTF-16 ranges. Reject offsets that split surrogate pairs.
use crate::{IndexState, MobileCatalog, storage::validate};
use datalith_core::markdown::editing::{self, WikiLink};
use std::ops::Range;

#[derive(Clone, Copy, uniffi::Enum)]
pub enum NoteFormat {
    Bold,
    Italic,
    WikiLink,
}

#[derive(uniffi::Record)]
pub struct EditorChange {
    pub source: String,
    pub start: u32,
    pub end: u32,
}

#[derive(uniffi::Record)]
pub struct LinkSuggestion {
    pub path: String,
    pub label: String,
    pub detail: Option<String>,
}

fn byte_at(source: &str, offset: u32) -> Option<usize> {
    let mut remaining = usize::try_from(offset).ok()?;
    for (index, c) in source.char_indices() {
        if remaining == 0 {
            return Some(index);
        }
        remaining = remaining.checked_sub(c.len_utf16())?;
    }
    (remaining == 0).then_some(source.len())
}

fn replace(
    mut source: String,
    range: Range<usize>,
    value: &str,
    inner: Range<usize>,
) -> Option<EditorChange> {
    let prefix = source.get(..range.start)?.encode_utf16().count();
    let units =
        |at| u32::try_from(prefix.checked_add(value.get(..at)?.encode_utf16().count())?).ok();
    let start = units(inner.start)?;
    let end = units(inner.end)?;
    source.get(range.clone())?;
    source.replace_range(range, value);
    Some(EditorChange { source, start, end })
}

#[uniffi::export]
#[must_use]
pub fn format_selection(
    source: String,
    start: u32,
    end: u32,
    style: NoteFormat,
) -> Option<EditorChange> {
    let range = byte_at(&source, start)?..byte_at(&source, end)?;
    let (open, close) = match style {
        NoteFormat::Bold => ("**", "**"),
        NoteFormat::Italic => ("*", "*"),
        NoteFormat::WikiLink => ("[[", "]]"),
    };
    let (replacement, inner) = editing::toggle_wrap(source.get(range.clone())?, open, close);
    replace(source, range, &replacement, inner)
}

/// None means the editor should handle Return normally.
#[uniffi::export]
#[must_use]
pub fn continue_list(source: String, cursor: u32) -> Option<EditorChange> {
    let (range, value) = editing::continue_list(&source, byte_at(&source, cursor)?)?;
    if !range.is_empty() {
        let token = source.get(range.clone())?.split_ascii_whitespace().next()?;
        if token.ends_with(['.', ')']) && !panel::numbered_item(&source, range.start, token) {
            return None;
        }
    }
    replace(source, range, &value, value.len()..value.len())
}

impl MobileCatalog {
    fn completion(&self, current: &str, source: &str, cursor: u32) -> Option<WikiLink> {
        validate(current).ok()?;
        if self.state() != IndexState::Ready {
            return None;
        }
        let offset = byte_at(source, cursor)?;
        let before = source.get(..offset)?.rsplit('\n').next()?;
        let link = editing::wiki_link_at(
            before,
            source.get(offset..)?,
            offset.checked_sub(before.len())?,
        )?;
        (link.query.chars().count() >= editing::MIN_QUERY_CHARS).then_some(link)
    }
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn link_suggestions(
        &self,
        current: &str,
        source: &str,
        cursor: u32,
    ) -> Vec<LinkSuggestion> {
        let Some(link) = self.completion(current, source, cursor) else {
            return Vec::new();
        };
        self.index
            .suggest_wiki_links(
                &link.query,
                Some(&self.index.root().join(current)),
                editing::MAX_SUGGESTIONS,
            )
            .into_iter()
            .map(|item| LinkSuggestion {
                path: item.path,
                label: item.label,
                detail: item.detail,
            })
            .collect()
    }

    /// Check the current query and destination again before committing a suggestion.
    #[must_use]
    pub fn accept_link(
        &self,
        current: &str,
        source: String,
        cursor: u32,
        path: &str,
    ) -> Option<EditorChange> {
        let link = self.completion(current, &source, cursor)?;
        let item = self
            .link_suggestions(current, &source, cursor)
            .into_iter()
            .find(|item| item.path == path)?;
        let paths = self.link_paths();
        let mut target = self.index.wiki_link_target(path, &item.label);
        if paths.resolve(current, &target).as_deref() != Some(path) {
            target = datalith_core::links::qualified_target(path);
            if paths.resolve(current, &target).as_deref() != Some(path) {
                return None;
            }
        }
        let value = format!("[[{target}]]");
        replace(
            source,
            link.replace_start..link.replace_end,
            &value,
            value.len()..value.len(),
        )
    }
}

#[derive(uniffi::Record)]
pub struct ListIndentation {
    pub can_indent: bool,
    pub can_outdent: bool,
}

#[uniffi::export]
#[must_use]
pub fn list_indentation(source: &str, start: u32, end: u32) -> ListIndentation {
    let possible = |outdent| {
        let selection = byte_at(source, start)?..byte_at(source, end)?;
        editing::list_indents(source, selection, outdent)
    };
    ListIndentation {
        can_indent: possible(false).is_some(),
        can_outdent: possible(true).is_some(),
    }
}

/// Apply one change to the whole selection. Only ASCII indentation changes,
/// so the byte deltas are also the UTF-16 deltas.
#[uniffi::export]
#[must_use]
pub fn indent_list(
    mut source: String,
    start: u32,
    end: u32,
    outdent: bool,
) -> Option<EditorChange> {
    let mut selection = byte_at(&source, start)?..byte_at(&source, end)?;
    let edits = editing::list_indents(&source, selection.clone(), outdent)?;
    for (range, insert) in edits.into_iter().rev() {
        let shift = |offset: usize| {
            if offset < range.start {
                Some(offset)
            } else {
                offset
                    .max(range.end)
                    .checked_sub(range.len())?
                    .checked_add(insert.len())
            }
        };
        selection = shift(selection.start)?..shift(selection.end)?;
        source.replace_range(range, &insert);
    }
    let units = |end| u32::try_from(source.get(..end)?.encode_utf16().count()).ok();
    Some(EditorChange {
        start: units(selection.start)?,
        end: units(selection.end)?,
        source,
    })
}

#[derive(Default, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Each independent formatting key has a selected state in both bindings"
)]
pub struct ActiveStyles {
    pub bold: bool,
    pub italic: bool,
    pub link: bool,
    pub heading: bool,
    pub list: bool,
    pub task: bool,
}

#[uniffi::export]
#[must_use]
pub fn active_styles(source: &str, start: u32, end: u32) -> ActiveStyles {
    use editing::SelectionStyle as Style;
    let (Some(a), Some(b)) = (byte_at(source, start), byte_at(source, end)) else {
        return ActiveStyles::default();
    };
    let styles = editing::selection_styles(source, a..b);
    ActiveStyles {
        bold: styles.contains(&Style::Bold),
        italic: styles.contains(&Style::Italic),
        link: styles.contains(&Style::Link),
        heading: styles.contains(&Style::Heading),
        list: styles.contains(&Style::List),
        task: styles.contains(&Style::Task),
    }
}

mod panel;
pub use panel::{NoteAction, active_note_actions, apply_note_action};
