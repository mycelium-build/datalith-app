//! A note in reading, as blocks the shells draw natively (architecture §2.3, §8.3: one model for
//! both apps, replacing the two old crates' `markdown.rs`).
//!
//! The desktop's parser (`datalith_core::markdown::parse_markdown`) gives the structure; a second,
//! offset-keeping `CommonMark` pass over the unmodified source finds where each leaf sits, so every
//! block and span carries its source range in UTF-16 code units, as both text widgets count. A
//! tap reports a block and a span; the core keeps each span's link and each block's task here, and
//! decides what the tap does (`crate::document`).

use std::collections::VecDeque;
use std::ops::Range;

use datalith_core::markdown::{FrontmatterValue, MarkdownBlock, MarkdownInline, parse_markdown};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

listed_enum! {
/// What a block is (a closed kind): each shell draws every kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ReaderBlockKind {
    /// `level` 1 to 6.
    Heading,
    #[default]
    Paragraph,
    /// An item of a list: `level` is its nesting depth, `number` its number in an ordered list,
    /// `task` its checkbox.
    ListItem,
    Code,
    Rule,
    /// Its spans carry `row` and `column`; row 0 is the header.
    Table,
    /// A paragraph that holds one image only.
    Image,
}
}

listed_enum! {
/// What a span is (a closed kind): its colour and what a tap on it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SpanRole {
    #[default]
    Text,
    /// A Markdown link or a URL: a tap follows it.
    Link,
    /// A wiki link to a file of the vault: a tap follows it.
    Wikilink,
    /// A wiki link to no file of the vault: drawn muted; a tap says it is not found.
    UnresolvedWikilink,
    /// An image: `file` is the vault file it shows, if it is one.
    Image,
}
}

/// A run of text with one style and one role.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ReaderSpan {
    pub text: String,
    pub role: SpanRole,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Where it sits in the note's source, in UTF-16 code units.
    pub source_start: u32,
    pub source_end: u32,
    /// A table cell's row (0 is the header) and column.
    pub row: u32,
    pub column: u32,
    /// The vault-relative file an image span shows (its bytes come through the data plane).
    pub file: Option<String>,
}

/// A block of the note, flattened: nested lists and quotes become items with a depth.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ReaderBlock {
    /// Its index in `ReaderView::blocks`: the row id, sent back in `ReaderTapped`.
    pub id: u32,
    pub kind: ReaderBlockKind,
    /// A heading's level, or a list item's nesting depth from 0.
    pub level: u32,
    /// How many quotes it sits in.
    pub quote_depth: u32,
    /// An ordered list item's number.
    pub number: Option<u64>,
    /// A task list item's checkbox: checked or not.
    pub task: Option<bool>,
    pub spans: Vec<ReaderSpan>,
    /// Where it sits in the note's source, in UTF-16 code units.
    pub source_start: u32,
    pub source_end: u32,
}

listed_enum! {
/// One value of a property (a closed kind).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ReaderValue {
    Text { text: String },
    /// Drawn as a checkbox that cannot be changed in reading, as on the desktop.
    Boolean { checked: bool },
    /// A link: a tap follows it.
    Link { label: String },
}
}

/// A property of the front matter, shown in the properties card.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ReaderProperty {
    pub key: String,
    pub values: Vec<ReaderValue>,
    /// Where its line starts in the source, in UTF-16 code units: a double tap edits there.
    pub source_offset: u32,
}

/// A note in reading.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ReaderView {
    /// The front matter's properties, for the card above the blocks.
    pub properties: Vec<ReaderProperty>,
    /// The front matter could not be read: the card says so.
    pub properties_error: Option<String>,
    pub blocks: Vec<ReaderBlock>,
    /// Shown instead of blocks when the note is empty.
    pub placeholder: Option<String>,
    /// A task checkbox toggles on a tap: false in a read-only vault, where they are inert.
    pub tasks_enabled: bool,
    /// The name of two taps (editing there), for the `VoiceOver` and `TalkBack` action that does
    /// the same: `None` in a read-only vault, which never edits.
    pub edit_action: Option<String>,
    /// The name of one tap on an image span whose `file` is set (the core shows that file), for
    /// the `VoiceOver` and `TalkBack` action that does the same.
    pub image_action: String,
}

/// A rendered note and what the core keeps beside it to act on taps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub view: ReaderView,
    /// Per block, per span: the link it follows (a URL as the parser gives it).
    pub links: Vec<Vec<Option<String>>>,
    /// Per block: where its task's mark (the character between the brackets) sits in the
    /// source, in bytes. The writer finds the task by the same offset
    /// (`datalith_core::markdown::source::toggle_task_at`), so a tap never toggles another task,
    /// whatever markers the reader shows no checkbox for.
    pub tasks: Vec<Option<usize>>,
    /// Per property, per value: the link a value follows.
    pub property_links: Vec<Vec<Option<String>>>,
}

impl Rendered {
    /// The link of `span` in `block`, if it is one.
    #[must_use]
    pub fn link(&self, block: u32, span: u32) -> Option<&str> {
        self.links
            .get(usize::try_from(block).ok()?)?
            .get(usize::try_from(span).ok()?)?
            .as_deref()
    }

    /// Where the task mark of `block` sits in the source (bytes), and whether it is checked as
    /// shown.
    #[must_use]
    pub fn task(&self, block: u32) -> Option<(usize, bool)> {
        let at = usize::try_from(block).ok()?;
        let mark = (*self.tasks.get(at)?)?;
        let checked = self.view.blocks.get(at)?.task?;
        Some((mark, checked))
    }

    /// The vault file an image span shows, if it is one.
    #[must_use]
    pub fn image(&self, block: u32, span: u32) -> Option<&str> {
        self.view
            .blocks
            .get(usize::try_from(block).ok()?)?
            .spans
            .get(usize::try_from(span).ok()?)
            .filter(|span| span.role == SpanRole::Image)?
            .file
            .as_deref()
    }

    /// The span of `block` a press reported: `span` when given, else the one holding
    /// `source_offset` (UTF-16).
    #[must_use]
    pub fn span_at(&self, block: u32, span: Option<u32>, source_offset: u32) -> Option<u32> {
        if span.is_some() {
            return span;
        }
        let spans = &self.view.blocks.get(usize::try_from(block).ok()?)?.spans;
        let at = spans
            .iter()
            .position(|span| (span.source_start..span.source_end).contains(&source_offset))?;
        u32::try_from(at).ok()
    }

    /// The link of a property's value, if it is one.
    #[must_use]
    pub fn property_link(&self, property: u32, value: u32) -> Option<&str> {
        self.property_links
            .get(usize::try_from(property).ok()?)?
            .get(usize::try_from(value).ok()?)?
            .as_deref()
    }
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// A span before its link is resolved.
#[derive(Clone, Default)]
struct Draft {
    span: ReaderSpan,
    link: Option<String>,
    wiki: bool,
    image: bool,
}

struct Leaf {
    bytes: Range<usize>,
    block: Range<usize>,
    wiki: bool,
}

/// Where the parser's leaves sit in the unmodified body.
struct Positions<'a> {
    text: &'a str,
    /// The UTF-16 offset of each byte, plus the end.
    offsets: Vec<u32>,
    leaves: VecDeque<Leaf>,
    end: usize,
}

impl<'a> Positions<'a> {
    fn new(text: &'a str) -> Self {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_WIKILINKS;
        let mut leaves = VecDeque::new();
        let mut containers = Vec::new();
        let mut wiki = false;
        let mut empty_blocks = Vec::new();
        for (event, bytes) in Parser::new_ext(text, options).into_offset_iter() {
            match event {
                Event::Start(ref tag) => {
                    let is_block = matches!(
                        tag,
                        Tag::Item
                            | Tag::Paragraph
                            | Tag::Heading { .. }
                            | Tag::Table(_)
                            | Tag::CodeBlock(_)
                    );
                    if matches!(tag, Tag::Link { .. } | Tag::Image { .. }) {
                        wiki = text
                            .get(bytes.clone())
                            .is_some_and(|s| s.trim_start_matches('!').starts_with("[["));
                    }
                    let can_be_empty = matches!(
                        tag,
                        Tag::Heading { .. } | Tag::CodeBlock(_) | Tag::Image { .. }
                    );
                    empty_blocks.push(can_be_empty.then_some((leaves.len(), bytes.clone())));
                    containers.push(is_block.then_some(bytes));
                }
                Event::End(tag) => {
                    if let Some((before, block)) = empty_blocks.pop().flatten()
                        && before == leaves.len()
                    {
                        leaves.push_back(Leaf {
                            bytes: block.start..block.start,
                            block,
                            wiki,
                        });
                    }
                    containers.pop();
                    if matches!(tag, TagEnd::Link | TagEnd::Image) {
                        wiki = false;
                    }
                }
                Event::Text(_)
                | Event::Code(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::Rule => {
                    let block = containers
                        .iter()
                        .rev()
                        .flatten()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| bytes.clone());
                    leaves.push_back(Leaf { bytes, block, wiki });
                }
                _ => {}
            }
        }
        let mut offsets = Vec::with_capacity(text.len().saturating_add(1));
        let mut offset = 0_u32;
        for ch in text.chars() {
            offsets.extend(std::iter::repeat_n(offset, ch.len_utf8()));
            offset = offset.saturating_add(u32::try_from(ch.len_utf16()).unwrap_or_default());
        }
        offsets.push(offset);
        Self {
            text,
            offsets,
            leaves,
            end: 0,
        }
    }

    fn range(&self, bytes: &Range<usize>) -> (u32, u32) {
        let start = self.offsets.get(bytes.start).copied().unwrap_or_default();
        let end = self.offsets.get(bytes.end).copied().unwrap_or(start);
        (start, end.max(start))
    }

    /// The source range of the next leaf, which renders as `value`.
    fn take(&mut self, value: &str) -> ((u32, u32), bool) {
        // The desktop parser splits a decreasing quote depth into separate blocks, which removes
        // the soft break CommonMark emits between them in the original document.
        while value != "\n"
            && self.leaves.front().is_some_and(|leaf| {
                self.text
                    .get(leaf.bytes.clone())
                    .is_some_and(|raw| raw == "\n" || raw == "\r\n")
            })
        {
            self.leaves.pop_front();
        }
        let Some(leaf) = self.leaves.pop_front() else {
            return (self.range(&(self.end..self.end)), false);
        };
        let mut bytes = leaf.bytes;
        self.end = leaf.block.end;
        // A code event includes its backticks; a fenced code block can span several text events.
        let raw = self.text.get(bytes.clone()).unwrap_or_default();
        if let Some(start) = raw.find(value).filter(|_| !value.is_empty()) {
            bytes.start = bytes.start.saturating_add(start);
            bytes.end = bytes.start.saturating_add(value.len());
        } else if self
            .text
            .get(bytes.start..)
            .is_some_and(|rest| rest.starts_with(value))
        {
            bytes.end = bytes.start.saturating_add(value.len());
            while self
                .leaves
                .front()
                .is_some_and(|next| next.bytes.start < bytes.end)
            {
                self.leaves.pop_front();
            }
        }
        (self.range(&bytes), leaf.wiki)
    }

    /// The source range of a code block's content: every leaf of the block, which an indented
    /// block splits into one per line (its indentation between them), so none is left for the
    /// next block.
    fn take_code(&mut self) -> (u32, u32) {
        let Some(first) = self.leaves.pop_front() else {
            return self.range(&(self.end..self.end));
        };
        let mut bytes = first.bytes;
        while let Some(next) = self.leaves.front().filter(|next| next.block == first.block) {
            bytes.end = next.bytes.end.max(bytes.end);
            self.leaves.pop_front();
        }
        self.end = first.block.end;
        self.range(&bytes)
    }

    fn inlines(&mut self, values: &[MarkdownInline], style: &Draft, spans: &mut Vec<Draft>) {
        for inline in values {
            let mut span = style.clone();
            let text = match inline {
                MarkdownInline::Strong(children) => {
                    span.span.bold = true;
                    self.inlines(children, &span, spans);
                    continue;
                }
                MarkdownInline::Emphasis(children) => {
                    span.span.italic = true;
                    self.inlines(children, &span, spans);
                    continue;
                }
                MarkdownInline::Link { url, content } => {
                    span.link = Some(url.clone());
                    self.inlines(content, &span, spans);
                    continue;
                }
                MarkdownInline::Image { url, alt } => {
                    span.image = true;
                    span.link = Some(url.clone());
                    alt
                }
                MarkdownInline::Code(text) => {
                    span.span.code = true;
                    text
                }
                MarkdownInline::Text(text) => text,
                MarkdownInline::Break => "\n",
            };
            let ((start, end), wiki) = self.take(text);
            span.span.source_start = start;
            span.span.source_end = end;
            span.wiki = wiki;
            text.clone_into(&mut span.span.text);
            spans.push(span);
        }
    }

    fn table(
        &mut self,
        headers: &[Vec<MarkdownInline>],
        rows: &[Vec<Vec<MarkdownInline>>],
        start: usize,
        spans: &mut Vec<Draft>,
    ) {
        for (i, cells) in std::iter::once(headers)
            .chain(rows.iter().map(Vec::as_slice))
            .enumerate()
        {
            for (j, cell) in cells.iter().enumerate() {
                let mut style = Draft::default();
                style.span.bold = i == 0;
                style.span.row = u32::try_from(i).unwrap_or_default();
                style.span.column = u32::try_from(j).unwrap_or_default();
                let before = spans.len();
                self.inlines(cell, &style, spans);
                if spans.len() == before {
                    let (at, _) = self.range(&(start..start));
                    style.span.source_start = at;
                    style.span.source_end = at;
                    spans.push(style);
                }
            }
        }
    }

    fn blocks(
        &mut self,
        blocks: &[MarkdownBlock],
        depth: u32,
        quote: u32,
        output: &mut Vec<(ReaderBlock, Vec<Draft>)>,
    ) {
        for block in blocks {
            let mut row = ReaderBlock {
                quote_depth: quote,
                ..ReaderBlock::default()
            };
            let mut spans = Vec::new();
            let start = self
                .leaves
                .front()
                .map_or(self.end, |leaf| leaf.block.start);
            let style = Draft::default();
            match block {
                MarkdownBlock::Heading { level, content } => {
                    row.kind = ReaderBlockKind::Heading;
                    row.level = *level;
                    if content.is_empty() {
                        self.take("");
                    }
                    self.inlines(content, &style, &mut spans);
                }
                MarkdownBlock::Paragraph(content) => {
                    self.inlines(content, &style, &mut spans);
                    if matches!(spans.as_slice(), [span] if span.image) {
                        row.kind = ReaderBlockKind::Image;
                    }
                }
                MarkdownBlock::List { start, items } => {
                    for (index, item) in items.iter().enumerate() {
                        let first = output.len();
                        let number = start
                            .map(|n| n.saturating_add(u64::try_from(index).unwrap_or_default()));
                        self.blocks(&item.blocks, depth.saturating_add(1), quote, output);
                        if let Some((head, _)) = output.get_mut(first) {
                            head.kind = ReaderBlockKind::ListItem;
                            head.level = depth;
                            head.task = item.task;
                            head.number = number;
                        }
                    }
                    continue;
                }
                MarkdownBlock::BlockQuote(children) => {
                    self.blocks(children, depth, quote.saturating_add(1), output);
                    continue;
                }
                MarkdownBlock::Code { content, .. } => {
                    row.kind = ReaderBlockKind::Code;
                    let (source_start, source_end) = self.take_code();
                    let mut code = style;
                    code.span.text.clone_from(content);
                    code.span.code = true;
                    code.span.source_start = source_start;
                    code.span.source_end = source_end;
                    spans.push(code);
                }
                MarkdownBlock::Rule => {
                    row.kind = ReaderBlockKind::Rule;
                    self.take("");
                }
                MarkdownBlock::Table { headers, rows } => {
                    row.kind = ReaderBlockKind::Table;
                    self.table(headers, rows, start, &mut spans);
                }
            }
            (row.source_start, row.source_end) = self.range(&(start..self.end));
            output.push((row, spans));
        }
    }
}

/// Where the line of property `key` starts in the front matter `raw`, in UTF-16 code units: the
/// shallowest line that defines it, or the front matter's start.
fn property_offset(raw: &str, key: &str) -> u32 {
    let double_quoted = format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""));
    let single_quoted = format!("'{}'", key.replace('\'', "''"));
    let mut offset = 0_u32;
    let mut best: Option<(usize, u32)> = None;
    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len().saturating_sub(trimmed.len());
        if [key, &double_quoted, &single_quoted].iter().any(|prefix| {
            trimmed
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
        }) && best.is_none_or(|(depth, _)| indent < depth)
        {
            best = Some((indent, offset));
            if indent == 0 {
                break;
            }
        }
        offset = offset.saturating_add(units(line));
    }
    best.map_or(0, |(_, offset)| offset)
}

/// Renders `text`. `resolve` gives the vault-relative file a link leads to, if any: wiki links
/// that lead nowhere are drawn unresolved, and images show their file.
pub fn render(text: &str, resolve: &mut dyn FnMut(&str) -> Option<String>) -> Rendered {
    let document = parse_markdown(text);
    let mut rendered = Rendered::default();
    let body = if let Some(frontmatter) = document.frontmatter
        && let Some(end) = text.find("\n---")
    {
        let length = end.saturating_add(4);
        let raw = text.get(..length).unwrap_or_default();
        rendered.view.properties_error = frontmatter.error;
        for property in frontmatter.properties {
            let mut links = Vec::new();
            let values = property
                .values
                .into_iter()
                .map(|value| match value {
                    FrontmatterValue::Text(text) => {
                        links.push(None);
                        ReaderValue::Text { text }
                    }
                    FrontmatterValue::Boolean(checked) => {
                        links.push(None);
                        ReaderValue::Boolean { checked }
                    }
                    FrontmatterValue::Link { label, target } => {
                        links.push(Some(target));
                        ReaderValue::Link { label }
                    }
                })
                .collect();
            rendered.property_links.push(links);
            rendered.view.properties.push(ReaderProperty {
                source_offset: property_offset(raw, &property.key),
                key: property.key,
                values,
            });
        }
        text.get(length..).unwrap_or_default()
    } else {
        text
    };
    let base = units(
        text.get(..text.len().saturating_sub(body.len()))
            .unwrap_or_default(),
    );
    let mut drafts = Vec::new();
    Positions::new(body).blocks(&document.blocks, 0, 0, &mut drafts);
    // Every task marker of the source, as the writer finds them, with its UTF-16 offset.
    let markers: Vec<(usize, u32)> = datalith_core::markdown::source::task_markers(text)
        .into_iter()
        .map(|marker| {
            let start = marker.mark.start;
            (start, units(text.get(..start).unwrap_or_default()))
        })
        .collect();
    for (index, (mut block, spans)) in drafts.into_iter().enumerate() {
        block.id = u32::try_from(index).unwrap_or(u32::MAX);
        block.source_start = block.source_start.saturating_add(base);
        block.source_end = block.source_end.saturating_add(base);
        // A task's marker is the last one before its text.
        let text_start = spans.first().map_or(block.source_end, |draft| {
            draft.span.source_start.saturating_add(base)
        });
        rendered.tasks.push(block.task.and_then(|_| {
            markers
                .iter()
                .rev()
                .find(|(_, at)| *at < text_start)
                .map(|(mark, _)| *mark)
        }));
        let mut links = Vec::with_capacity(spans.len());
        for draft in spans {
            let mut span = draft.span;
            span.source_start = span.source_start.saturating_add(base);
            span.source_end = span.source_end.saturating_add(base);
            let file = draft.link.as_deref().and_then(&mut *resolve);
            span.role = match (draft.image, draft.wiki, &draft.link) {
                (true, _, _) => SpanRole::Image,
                (false, _, None) => SpanRole::Text,
                (false, true, Some(_)) if file.is_some() => SpanRole::Wikilink,
                (false, true, Some(_)) => SpanRole::UnresolvedWikilink,
                (false, false, Some(_)) => SpanRole::Link,
            };
            if draft.image {
                span.file = file;
            }
            // An image is not followed as a link: a tap shows its file (`Rendered::image`).
            links.push(draft.link.filter(|_| !draft.image));
            block.spans.push(span);
        }
        rendered.links.push(links);
        rendered.view.blocks.push(block);
    }
    rendered
}

#[cfg(test)]
#[allow(
    clippy::indexing_slicing,
    reason = "a test indexes the blocks it just rendered"
)]
mod tests {
    use super::{ReaderBlockKind, ReaderValue, SpanRole, render};

    fn utf16(text: &str, start: u32, end: u32) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        let range = units
            .get(usize::try_from(start).unwrap_or(0)..usize::try_from(end).unwrap_or(0))
            .unwrap_or_default();
        String::from_utf16_lossy(range)
    }

    #[test]
    fn spans_point_at_their_source_in_utf16() {
        let text = "---\ntitle: Ünïcode\ndone: true\n---\n# Hé 😀\n\nSee [[Basics|the basics]] and [x](https://example.com), **bold** `code`.\n\n- [ ] one\n- [x] two\n  1. nested\n\n> quoted [[Nowhere]]\n\n| A | B |\n|---|---|\n| 1 | 😀 |\n\n![[cover.png]]\n";
        let mut resolve = |url: &str| match url {
            "Basics" => Some("Basics.md".to_owned()),
            "cover.png" => Some("img/cover.png".to_owned()),
            _ => None,
        };
        let rendered = render(text, &mut resolve);
        let view = &rendered.view;
        // Every span's range reads back its own text in the source.
        for block in &view.blocks {
            for span in &block.spans {
                if block.kind != ReaderBlockKind::Image && !span.text.is_empty() {
                    assert_eq!(
                        utf16(text, span.source_start, span.source_end),
                        span.text,
                        "{block:?}"
                    );
                }
            }
        }
        let kinds: Vec<ReaderBlockKind> = view.blocks.iter().map(|block| block.kind).collect();
        assert_eq!(
            kinds,
            [
                ReaderBlockKind::Heading,
                ReaderBlockKind::Paragraph,
                ReaderBlockKind::ListItem,
                ReaderBlockKind::ListItem,
                ReaderBlockKind::ListItem,
                ReaderBlockKind::Paragraph,
                ReaderBlockKind::Table,
                ReaderBlockKind::Image,
            ]
        );
        let roles: Vec<SpanRole> = view.blocks[1].spans.iter().map(|span| span.role).collect();
        assert!(roles.contains(&SpanRole::Wikilink) && roles.contains(&SpanRole::Link));
        assert_eq!(view.blocks[5].quote_depth, 1);
        assert_eq!(view.blocks[5].spans[1].role, SpanRole::UnresolvedWikilink);
        assert_eq!(view.blocks[7].spans[0].role, SpanRole::Image);
        assert_eq!(
            view.blocks[7].spans[0].file.as_deref(),
            Some("img/cover.png")
        );
        // Tasks are named by where their mark sits; the nested item is numbered and deeper.
        let mark = |task: &str| text.find(task).map(|at| at.saturating_add(1));
        assert_eq!(
            rendered.task(2).map(|(at, c)| (Some(at), c)),
            Some((mark("[ ] one"), false))
        );
        assert_eq!(
            rendered.task(3).map(|(at, c)| (Some(at), c)),
            Some((mark("[x] two"), true))
        );
        assert_eq!(rendered.task(4), None);
        assert_eq!((view.blocks[4].level, view.blocks[4].number), (1, Some(1)));
        // Links are kept per span, images are not followed.
        let link = view.blocks[1]
            .spans
            .iter()
            .position(|span| span.role == SpanRole::Wikilink)
            .and_then(|at| u32::try_from(at).ok());
        assert_eq!(link.and_then(|at| rendered.link(1, at)), Some("Basics"));
        assert_eq!(rendered.link(7, 0), None);
        // Properties, with the line each starts on.
        assert_eq!(view.properties.len(), 2);
        assert_eq!(
            utf16(text, view.properties[1].source_offset, 30),
            "done: true\n"
        );
        assert_eq!(
            view.properties[1].values,
            [ReaderValue::Boolean { checked: true }]
        );
        // The heading starts after the front matter.
        assert_eq!(
            utf16(text, view.blocks[0].source_start, view.blocks[0].source_end).trim_end(),
            "# Hé 😀"
        );
    }

    /// S2C review, bug A4: over every kind of block, each span reads back exactly its own text
    /// in the source, so two taps k units into a span put the caret k units into its source, not
    /// one before or after; and the spans run forward, none reaching back into an earlier block.
    #[test]
    fn carets_land_exactly_over_every_kind_of_block() {
        let text = "---\ntitle: T\ntags: [a]\n---\n# Heading é\n\nPara *one* and `code`.\n\n```rust\nfn main() {}\n```\n\n    indented a\n    indented b\n\nAfter indented.\n\n- tight one\n- tight two\n\nBetween.\n\n- loose one\n\n- loose two\n\n1. first\n\n   second para\n2. next 😀\n\n> quoted\n> more\n\n> > deep\n\n| A | B |\n|---|---|\n| x | 😀 |\n\n- [ ] task\n\n      code in a list\n\n***\n\n## Tail\n\nLast words.\n";
        let rendered = render(text, &mut |_| None);
        let mut last_end = 0_u32;
        let mut seen = Vec::new();
        for block in &rendered.view.blocks {
            for span in block.spans.iter().filter(|span| !span.text.is_empty()) {
                let source = utf16(text, span.source_start, span.source_end);
                if block.kind == ReaderBlockKind::Code {
                    // An indented block's source holds its indentation; the text does not.
                    let unindented: String = source
                        .split_inclusive('\n')
                        .map(|line| line.strip_prefix("    ").unwrap_or(line))
                        .collect();
                    assert_eq!(unindented.trim_end(), span.text.trim_end(), "{block:?}");
                } else {
                    assert_eq!(source, span.text, "{block:?}");
                }
                assert!(span.source_start >= last_end, "{span:?} reaches back");
                last_end = span.source_end;
                seen.push(span.text.clone());
            }
        }
        for expected in [
            "Heading é",
            "fn main() {}\n",
            "After indented.",
            "loose two",
            "second para",
            "deep",
            "😀",
            "code in a list\n",
            "Last words.",
        ] {
            assert!(
                seen.iter()
                    .any(|text| text.trim_end() == expected.trim_end()),
                "{expected:?} not in {seen:?}"
            );
        }
    }

    #[test]
    fn an_empty_note_has_no_blocks() {
        let rendered = render("", &mut |_| None);
        assert!(rendered.view.blocks.is_empty() && rendered.view.properties.is_empty());
    }
}
