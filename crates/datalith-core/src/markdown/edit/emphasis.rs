//! Bold, italic and the wikilink key: wrapping the selection in markers, or removing them.
//!
//! Two rules live here (architecture §11, decision 5):
//! - [`toggle_wrap`], the desktop's: it unwraps only a selection that is exactly a wrapped run.
//!   The desktop's Bold, Italic and Insert Wikilink actions call it, and the mobile wikilink key
//!   uses it through [`wrap_plan`].
//! - [`toggle_emphasis`], the mobile rule (from iOS `EmphasisEdit.swift`): a caret or a selection
//!   inside a `*`, `**` or `***` run removes the marker.

use std::ops::Range;

use super::EditPlan;

/// The text replacing `selected`, and the range of its inner text.
#[must_use]
pub fn toggle_wrap(selected: &str, open: &str, close: &str) -> (String, Range<usize>) {
    let unwrapped = selected
        .strip_prefix(open)
        .and_then(|rest| rest.strip_suffix(close))
        .filter(|_| selected.len() >= open.len().saturating_add(close.len()));
    unwrapped.map_or_else(
        || {
            let inner_end = open.len().saturating_add(selected.len());
            (format!("{open}{selected}{close}"), open.len()..inner_end)
        },
        |inner| (inner.to_owned(), 0..inner.len()),
    )
}

/// [`toggle_wrap`] on `selection` of `text`, as a plan that selects the inner text.
#[must_use]
pub fn wrap_plan(text: &str, selection: Range<usize>, open: &str, close: &str) -> Option<EditPlan> {
    let selected = text.get(selection.clone())?;
    let (replacement, inner) = toggle_wrap(selected, open, close);
    let inner =
        selection.start.saturating_add(inner.start)..selection.start.saturating_add(inner.end);
    Some(EditPlan::single(selection, replacement, inner))
}

/// Which emphasis a key toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emphasis {
    /// `**`
    Bold,
    /// `*`
    Italic,
}

impl Emphasis {
    const fn marker(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
        }
    }

    /// Whether a run of `stars` stars carries this emphasis: `***` is both.
    const fn is_in(self, stars: usize) -> bool {
        match self {
            Self::Bold => stars >= 2,
            Self::Italic => stars % 2 == 1,
        }
    }
}

/// One emphasis run on a line: `stars` stars, the inner text, the same stars.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    whole: Range<usize>,
    inner: Range<usize>,
    stars: usize,
}

/// Bold or italic with the mobile rule (iOS `EmphasisEdit.swift`).
///
/// When the selection is a run's inner text or the whole run, or a caret is inside a run's
/// inner text, the key adds or removes its marker on that run (`***x***` loses `**` for Bold).
/// A selection inside a run that carries the emphasis removes it too (`**buy [milk] today**`
/// becomes `buy [milk] today` for Bold). Otherwise it wraps the selection. A list marker (`* `,
/// `* [ ] `) is never a delimiter.
///
/// A run is one to three stars, text without a star or a line break, and the same number of
/// stars, with no star on either side: the regular expression of iOS `EmphasisEdit.swift`.
#[must_use]
pub fn toggle_emphasis(
    text: &str,
    selection: Range<usize>,
    emphasis: Emphasis,
) -> Option<EditPlan> {
    let marker = emphasis.marker();
    let count = marker.len();
    let caret = selection.is_empty().then_some(selection.start);
    let region = super::line_start(text, selection.start)..region_end(text, &selection);
    let run = line_runs(text, region).into_iter().find(|run| {
        selection == run.inner
            || selection == run.whole
            || caret.is_some_and(|caret| run.inner.contains(&caret) || caret == run.inner.end)
            // A selection inside a run that carries the emphasis removes it (decision 5).
            || (emphasis.is_in(run.stars)
                && run.inner.start <= selection.start
                && selection.end <= run.inner.end)
    });
    let Some(run) = run else {
        let selected = text.get(selection.clone())?;
        let inner = selection.start.saturating_add(count)..selection.end.saturating_add(count);
        return Some(EditPlan::single(
            selection,
            format!("{marker}{selected}{marker}"),
            inner,
        ));
    };
    let remaining = if emphasis.is_in(run.stars) {
        run.stars.saturating_sub(count)
    } else {
        run.stars.saturating_add(count)
    };
    let stars = "*".repeat(remaining);
    let inner_text = text.get(run.inner.clone())?;
    let inner_start = run.whole.start.saturating_add(remaining);
    // The selection keeps its characters; the whole run selects its text.
    let moved = |offset: usize| inner_start.saturating_add(offset.saturating_sub(run.inner.start));
    let selection = if selection == run.whole {
        inner_start..inner_start.saturating_add(run.inner.len())
    } else {
        moved(selection.start)..moved(selection.end)
    };
    Some(EditPlan::single(
        run.whole,
        format!("{stars}{inner_text}{stars}"),
        selection,
    ))
}

/// The end of the last line the selection touches, after its line break.
fn region_end(text: &str, selection: &Range<usize>) -> usize {
    let last = if selection.is_empty() {
        selection.start
    } else {
        selection.end.saturating_sub(1)
    };
    let end = super::line_end(text, last);
    if end < text.len() {
        end.saturating_add(1)
    } else {
        end
    }
}

/// The emphasis runs of each line of `region`, after the line's list marker: the `*` of
/// `* item` or `* [ ] task` is never a delimiter.
fn line_runs(text: &str, region: Range<usize>) -> Vec<Run> {
    let mut found = Vec::new();
    let mut start = region.start;
    while start < region.end {
        let end = super::line_end(text, start).min(region.end);
        let marker = text
            .get(start..end)
            .and_then(super::list::list_prefix)
            .map_or(0, |(prefix, _)| prefix);
        found.extend(runs(text, start.saturating_add(marker)..end));
        start = end.saturating_add(1);
    }
    found
}

/// The emphasis runs of `region`, left to right, never overlapping.
fn runs(text: &str, region: Range<usize>) -> Vec<Run> {
    let Some(bytes) = text.as_bytes().get(region.clone()) else {
        return Vec::new();
    };
    let star = |at: usize| bytes.get(at) == Some(&b'*');
    let stars_from = |at: usize| {
        bytes.get(at..).map_or(0, |rest| {
            rest.iter().take_while(|&&byte| byte == b'*').count()
        })
    };
    let mut found = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let preceded = at.checked_sub(1).is_some_and(star);
        if !star(at) || preceded {
            at = at.saturating_add(1);
            continue;
        }
        let stars = stars_from(at);
        let inner_start = at.saturating_add(stars);
        let inner_len = bytes.get(inner_start..).map_or(0, |rest| {
            rest.iter()
                .take_while(|byte| !matches!(byte, b'*' | b'\r' | b'\n'))
                .count()
        });
        let inner_end = inner_start.saturating_add(inner_len);
        if stars <= 3 && inner_len > 0 && stars_from(inner_end) == stars {
            let end = inner_end.saturating_add(stars);
            found.push(Run {
                whole: region.start.saturating_add(at)..region.start.saturating_add(end),
                inner: region.start.saturating_add(inner_start)
                    ..region.start.saturating_add(inner_end),
                stars,
            });
            at = end;
        } else {
            at = inner_start;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::edit::marks::{marked, unmarked};

    #[test]
    fn toggle_wrap_wraps_then_unwraps() {
        assert_eq!(
            toggle_wrap("word", "**", "**"),
            ("**word**".to_owned(), 2..6)
        );
        assert_eq!(
            toggle_wrap("**word**", "**", "**"),
            ("word".to_owned(), 0..4)
        );
        assert_eq!(toggle_wrap("", "[[", "]]"), ("[[]]".to_owned(), 2..2));
        assert_eq!(toggle_wrap("*", "*", "*"), ("***".to_owned(), 1..2));
    }

    /// The mobile rule (architecture §11, decision 5): `|` is the caret, `[` `]` the selection.
    #[test]
    fn toggle_emphasis_table() {
        use Emphasis::{Bold, Italic};
        let table = [
            (Bold, "**bo|ld**", "bo|ld"),
            (Italic, "*it|al*", "it|al"),
            (Bold, "*it|al*", "***it|al***"),
            (Italic, "**bo|ld**", "***bo|ld***"),
            (Bold, "***x|y***", "*x|y*"),
            (Italic, "***x|y***", "**x|y**"),
            (Bold, "**|a**", "|a"),
            (Bold, "**a|**", "a|"),
            (Bold, "[bold]", "**[bold]**"),
            (Bold, "**[bold]**", "[bold]"),
            (Bold, "[**bold**]", "[bold]"),
            (Italic, "[*it*]", "[it]"),
            (Bold, "pl|ain", "pl**|**ain"),
            (Italic, "pl|ain", "pl*|*ain"),
            (Bold, "a **b** c|", "a **b** c**|**"),
            (Bold, "**a**|", "**a****|**"),
            (Bold, "x\n**b|**", "x\nb|"),
            (Bold, "🦀 **é|t**", "🦀 é|t"),
        ];
        for (emphasis, before, after) in table {
            let (text, selection) = marked(before);
            let plan = toggle_emphasis(&text, selection, emphasis).unwrap();
            let out = unmarked(&plan.apply(&text).unwrap(), &plan.selection);
            assert_eq!(out, after, "{emphasis:?} {before:?}");
        }
        // The desktop rule wraps a caret inside a run instead of removing it.
        assert_eq!(toggle_wrap("", "**", "**"), ("****".to_owned(), 2..2));
    }

    #[test]
    fn runs_follow_the_ios_expression() {
        let whole = |text: &str| {
            runs(text, 0..text.len())
                .into_iter()
                .map(|run| (text[run.whole].to_owned(), run.stars))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            whole("a **b** *c* ***d***"),
            [
                ("**b**".into(), 2),
                ("*c*".into(), 1),
                ("***d***".into(), 3)
            ]
        );
        assert_eq!(whole("****x****"), []);
        assert_eq!(whole("**a* b**"), []);
        assert_eq!(whole("**\n**"), []);
        assert_eq!(whole("****"), []);
        assert_eq!(whole("*é🦀*"), [("*é🦀*".into(), 1)]);
    }
}
