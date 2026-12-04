//! Syntax tinting of the note in editing (`EditorSession::styles`): written once for both apps.
//!
//! The source keeps every character; the tint says what each run is. Syntax (heading and
//! emphasis marks, list markers, brackets, a link's address, code fences, quote marks, the front
//! matter's delimiters and keys) is muted; content keeps the text colour, bold in a heading or
//! `**strong**`, italic in `*emphasis*`; a link's text and a `#tag` take the accent; a front
//! matter value the success colour, as the old Android editor drew them. Code is flagged, for its
//! background.
//!
//! The parse is datalith-core's (`CommonMark` with the same extensions, the front matter cut at
//! `markdown::source::body_start`), over the unmodified source with offsets, as the reader's
//! second pass does. Runs are in UTF-16 code units, as both text widgets count, never overlap, and
//! leave out plain text.

use std::ops::Range;

use datalith_core::markdown::source::body_start;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

listed_enum! {
/// The colour of a run of the source in editing (a closed kind): each shell draws every role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditorStyleRole {
    /// Content, in the text colour (with `bold`, `italic` or `code`).
    #[default]
    Text,
    /// Syntax: muted.
    Markup,
    /// A link's text, a wiki link's target, an image's alternative text: the accent.
    Link,
    /// A `#tag`: the accent.
    Tag,
    /// A front matter value: the success colour.
    Property,
}
}

/// A run of the source with one style. UTF-16, `start < end`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a record both shells read: each style is a flag of its own"
)]
pub struct EditorStyle {
    pub start: u32,
    pub end: u32,
    pub role: EditorStyleRole,
    /// In a heading, or `**strong**`.
    pub bold: bool,
    /// In `*emphasis*`.
    pub italic: bool,
    /// Inline code or a code block's content: drawn on the code background.
    pub code: bool,
    /// The level of the heading the run is in, 1 to 6, its marks included; 0 outside headings.
    /// The shells size it with `ThemeView::heading_scale`.
    pub heading: u8,
}

const MARKUP: u8 = 1;
const CONTENT: u8 = 1 << 1;
const BOLD: u8 = 1 << 2;
const ITALIC: u8 = 1 << 3;
const LINK: u8 = 1 << 4;
const TAG: u8 = 1 << 5;
const CODE: u8 = 1 << 6;
const PROPERTY: u8 = 1 << 7;

/// The style runs of `text`, in order: see the module.
#[must_use]
pub fn styles(text: &str) -> Vec<EditorStyle> {
    let mut flags = vec![0_u8; text.len()];
    let mut levels = vec![0_u8; text.len()];
    let body = body_start(text);
    front_matter(text.get(..body).unwrap_or_default(), &mut flags);
    let source = text.get(body..).unwrap_or_default();
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_WIKILINKS;
    let (mut strong, mut emphasis, mut heading, mut link, mut code) =
        (0_u32, 0_u32, 0_u32, 0_u32, 0_u32);
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        let range = range.start.saturating_add(body)..range.end.saturating_add(body);
        let content = |extra: u8| {
            let mut flag = CONTENT | extra;
            if strong > 0 || heading > 0 {
                flag |= BOLD;
            }
            if emphasis > 0 {
                flag |= ITALIC;
            }
            if link > 0 {
                flag |= LINK;
            }
            flag
        };
        match event {
            Event::Start(tag) => {
                // A container's own characters are syntax; its content marks over them.
                mark(&mut flags, &range, MARKUP);
                match tag {
                    Tag::Strong => strong = strong.saturating_add(1),
                    Tag::Emphasis => emphasis = emphasis.saturating_add(1),
                    Tag::Heading { level, .. } => {
                        heading = heading.saturating_add(1);
                        let end = range.end.min(levels.len());
                        for byte in levels
                            .get_mut(range.start.min(end)..end)
                            .unwrap_or_default()
                        {
                            *byte = heading_level(level);
                        }
                    }
                    Tag::Link { .. } | Tag::Image { .. } => link = link.saturating_add(1),
                    Tag::CodeBlock(_) => code = code.saturating_add(1),
                    _ => {}
                }
            }
            Event::End(tag) => match tag {
                TagEnd::Strong => strong = strong.saturating_sub(1),
                TagEnd::Emphasis => emphasis = emphasis.saturating_sub(1),
                TagEnd::Heading(_) => heading = heading.saturating_sub(1),
                TagEnd::Link | TagEnd::Image => link = link.saturating_sub(1),
                TagEnd::CodeBlock => code = code.saturating_sub(1),
                _ => {}
            },
            Event::Text(_) if code > 0 => mark(&mut flags, &range, CONTENT | CODE),
            Event::Text(_) => {
                mark(&mut flags, &range, content(0));
                if link == 0 {
                    tags(text, &range, &mut flags);
                }
            }
            Event::Code(_) => {
                mark(&mut flags, &range, MARKUP);
                mark(&mut flags, &code_content(text, &range), content(CODE));
            }
            // A line break inside a paragraph is plain: nothing to draw.
            Event::SoftBreak => mark(&mut flags, &range, CONTENT),
            Event::Html(_)
            | Event::InlineHtml(_)
            | Event::TaskListMarker(_)
            | Event::Rule
            | Event::FootnoteReference(_) => mark(&mut flags, &range, MARKUP),
            _ => {}
        }
    }
    runs(text, &flags, &levels)
}

/// A heading's level as a number, 1 to 6.
const fn heading_level(level: pulldown_cmark::HeadingLevel) -> u8 {
    match level {
        pulldown_cmark::HeadingLevel::H1 => 1,
        pulldown_cmark::HeadingLevel::H2 => 2,
        pulldown_cmark::HeadingLevel::H3 => 3,
        pulldown_cmark::HeadingLevel::H4 => 4,
        pulldown_cmark::HeadingLevel::H5 => 5,
        pulldown_cmark::HeadingLevel::H6 => 6,
    }
}

fn mark(flags: &mut [u8], range: &Range<usize>, flag: u8) {
    let end = range.end.min(flags.len());
    for byte in flags.get_mut(range.start.min(end)..end).unwrap_or_default() {
        // Content replaces the syntax of the containers it sits in; anything else adds up.
        if flag & CONTENT != 0 {
            *byte &= !MARKUP;
        }
        *byte |= flag;
    }
}

/// The front matter: its `---` lines and each key muted, each value (and a list's items) a
/// property.
fn front_matter(head: &str, flags: &mut [u8]) {
    let mut at = 0_usize;
    for line in head.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let end = at.saturating_add(body.len());
        if body.trim() == "---" {
            mark(flags, &(at..end), MARKUP);
        } else if let Some(colon) = body.find(':') {
            let value = at.saturating_add(colon).saturating_add(1);
            mark(flags, &(at..value), MARKUP);
            mark(flags, &(value..end), PROPERTY);
        } else {
            mark(flags, &(at..end), PROPERTY);
        }
        at = at.saturating_add(line.len());
    }
}

/// The content of inline code at `range`: inside its backtick runs.
fn code_content(text: &str, range: &Range<usize>) -> Range<usize> {
    let raw = text.get(range.clone()).unwrap_or_default();
    let ticks = raw.len().saturating_sub(raw.trim_start_matches('`').len());
    let closing = raw.len().saturating_sub(raw.trim_end_matches('`').len());
    let start = range.start.saturating_add(ticks);
    start..range.end.saturating_sub(closing).max(start)
}

/// Marks each `#tag` in the text at `range`, by the reader's rule.
fn tags(text: &str, range: &Range<usize>, flags: &mut [u8]) {
    let mut at = range.start;
    while let Some(found) = text
        .get(at..range.end)
        .and_then(|rest| rest.find('#'))
        .map(|found| at.saturating_add(found))
    {
        match crate::reader::tag_end(text, found).map(|end| end.min(range.end)) {
            Some(end) => {
                mark(flags, &(found..end), TAG);
                at = end;
            }
            None => at = found.saturating_add(1),
        }
    }
}

/// The style a byte's flags give, or `None` for plain text.
fn style_of(flag: u8) -> Option<(EditorStyleRole, bool, bool, bool)> {
    let style = if flag & PROPERTY != 0 {
        (EditorStyleRole::Property, false, false, false)
    } else if flag & CONTENT != 0 {
        let role = if flag & TAG != 0 {
            EditorStyleRole::Tag
        } else if flag & LINK != 0 {
            EditorStyleRole::Link
        } else {
            EditorStyleRole::Text
        };
        (role, flag & BOLD != 0, flag & ITALIC != 0, flag & CODE != 0)
    } else if flag & MARKUP != 0 {
        (EditorStyleRole::Markup, false, false, false)
    } else {
        return None;
    };
    (style != (EditorStyleRole::Text, false, false, false)).then_some(style)
}

/// The flags as runs of one style, in UTF-16.
fn runs(text: &str, flags: &[u8], levels: &[u8]) -> Vec<EditorStyle> {
    let mut out: Vec<EditorStyle> = Vec::new();
    let mut offset = 0_u32;
    for (byte, ch) in text.char_indices() {
        let width = u32::try_from(ch.len_utf16()).unwrap_or(1);
        let end = offset.saturating_add(width);
        let heading = levels.get(byte).copied().unwrap_or_default();
        if let Some((role, bold, italic, code)) = flags.get(byte).copied().and_then(style_of) {
            match out.last_mut() {
                Some(last)
                    if last.end == offset
                        && (last.role, last.bold, last.italic, last.code, last.heading)
                            == (role, bold, italic, code, heading) =>
                {
                    last.end = end;
                }
                _ => out.push(EditorStyle {
                    start: offset,
                    end,
                    role,
                    bold,
                    italic,
                    code,
                    heading,
                }),
            }
        }
        offset = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source text of each run, with its style.
    fn described(text: &str) -> Vec<(String, EditorStyleRole, bool, bool, bool)> {
        let units: Vec<u16> = text.encode_utf16().collect();
        styles(text)
            .into_iter()
            .map(|run| {
                let slice = units
                    .get(
                        usize::try_from(run.start).unwrap_or_default()
                            ..usize::try_from(run.end).unwrap_or_default(),
                    )
                    .unwrap_or_default();
                (
                    String::from_utf16_lossy(slice),
                    run.role,
                    run.bold,
                    run.italic,
                    run.code,
                )
            })
            .collect()
    }

    fn has(
        runs: &[(String, EditorStyleRole, bool, bool, bool)],
        text: &str,
        role: EditorStyleRole,
        flags: (bool, bool, bool),
    ) -> bool {
        runs.iter().any(|(run, r, bold, italic, code)| {
            run == text && *r == role && (*bold, *italic, *code) == flags
        })
    }

    #[test]
    fn headings_emphasis_links_code_and_tags_are_styled() {
        use EditorStyleRole::{Link, Markup, Property, Tag, Text};
        let text = "---\ntags: [a]\n---\n# Title\n\nSome **bold** and *it* with [site](https://x.org), [[Note]], `code` and #tag.\n\n```rust\nlet x = 1;\n```\n- [ ] task 🙂 [[Ünï]]\n";
        let runs = described(text);
        let expect = [
            ("---", Markup, (false, false, false)),
            ("tags:", Markup, (false, false, false)),
            (" [a]", Property, (false, false, false)),
            ("# ", Markup, (false, false, false)),
            ("Title", Text, (true, false, false)),
            ("**", Markup, (false, false, false)),
            ("bold", Text, (true, false, false)),
            ("it", Text, (false, true, false)),
            ("site", Link, (false, false, false)),
            ("](https://x.org)", Markup, (false, false, false)),
            ("Note", Link, (false, false, false)),
            ("code", Text, (false, false, true)),
            ("#tag", Tag, (false, false, false)),
            ("let x = 1;\n", Text, (false, false, true)),
            ("Ünï", Link, (false, false, false)),
        ];
        for (run, role, flags) in expect {
            assert!(
                has(&runs, run, role, flags),
                "{run:?} {role:?} {flags:?} in {runs:#?}"
            );
        }
        // Plain text is left out; runs never overlap and stay inside the text.
        assert!(!runs.iter().any(|(run, ..)| run.contains("Some")));
        let all = styles(text);
        let length = u32::try_from(text.encode_utf16().count()).unwrap_or_default();
        for (before, after) in all.iter().zip(all.iter().skip(1)) {
            assert!(before.end <= after.start);
        }
        assert!(
            all.iter()
                .all(|run| run.start < run.end && run.end <= length)
        );
    }

    #[test]
    fn nothing_to_style_gives_no_runs() {
        assert_eq!(styles(""), Vec::new());
        assert_eq!(styles("Just words.\nMore words."), Vec::new());
    }
}

#[cfg(test)]
mod heading_tests {
    use super::*;

    /// A heading's runs, its marks included, carry its level; the theme's scale sizes them.
    #[test]
    fn heading_runs_carry_their_level() {
        let runs = styles("# Title\n\n### Small\n\nBody **bold**\n");
        let level_at = |offset: u32| {
            runs.iter()
                .find(|run| run.start <= offset && offset < run.end)
                .map(|run| run.heading)
        };
        assert_eq!(level_at(0), Some(1));
        assert_eq!(level_at(3), Some(1));
        assert_eq!(level_at(9), Some(3));
        assert_eq!(level_at(14), Some(3));
        assert!(
            runs.iter()
                .filter(|run| run.start >= 19)
                .all(|run| run.heading == 0)
        );
    }
}
