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
    /// A `#tag`: drawn in the accent colour, as the old apps did; a tap does nothing.
    Tag,
}
}

/// A run of text with one style and one role.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a record both shells read: each style is a flag of its own"
)]
pub struct ReaderSpan {
    pub text: String,
    pub role: SpanRole,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Struck through (`~~text~~`).
    pub strikethrough: bool,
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
    /// The front matter as written (between its fences), when it could not be read: the card
    /// shows it as code under the error.
    pub properties_source: Option<String>,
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
    /// Boxed: a note read travels in job results, which stay small.
    pub view: Box<ReaderView>,
    /// Per block, per span: the link it follows (a URL as the parser gives it).
    pub links: Vec<Vec<Option<String>>>,
    /// Per block, per span: a wiki link's target as written (`My Note`, where the link is
    /// `My%20Note`), for the link sheet's title and Copy link.
    pub link_texts: Vec<Vec<Option<String>>>,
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

    /// What the link sheet shows and Copy link copies for `span` in `block`: a wiki link's target
    /// as written, if it is one.
    #[must_use]
    pub fn link_text(&self, block: u32, span: u32) -> Option<&str> {
        self.link_texts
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

/// A line without its line break.
fn words(text: &str) -> &str {
    text.trim_end_matches(['\n', '\r'])
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// A span before its link is resolved.
#[derive(Clone, Default)]
struct Draft {
    span: ReaderSpan,
    link: Option<String>,
    /// A wiki link's target as written.
    wiki: Option<String>,
    image: bool,
    tag: bool,
}

/// A leaf of the offset-keeping pass: where it sits, and what it sits in.
#[derive(Clone)]
struct Leaf {
    bytes: Range<usize>,
    block: Range<usize>,
    /// In a wiki link: its target as written.
    wiki: Option<String>,
    strike: bool,
}

/// Whether `#` at byte `at` of `source` starts a tag: at a word's start, with a letter or digit
/// after it. Returns the tag's end.
pub(crate) fn tag_end(source: &str, at: usize) -> Option<usize> {
    let before = source.get(..at)?.chars().next_back();
    if before.is_some_and(|c| c.is_alphanumeric() || c == '#' || c == '&') {
        return None;
    }
    let rest = source.get(at.saturating_add(1)..)?;
    if !rest.chars().next()?.is_alphanumeric() {
        return None;
    }
    let length = rest
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '/')))
        .unwrap_or(rest.len());
    Some(at.saturating_add(1).saturating_add(length))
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
        let mut wiki: Option<String> = None;
        let mut strike = 0_usize;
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
                    if let Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } = tag {
                        wiki = text
                            .get(bytes.clone())
                            .is_some_and(|s| s.trim_start_matches('!').starts_with("[["))
                            .then(|| dest_url.to_string());
                    }
                    if matches!(tag, Tag::Strikethrough) {
                        strike = strike.saturating_add(1);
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
                            wiki: wiki.clone(),
                            strike: strike > 0,
                        });
                    }
                    containers.pop();
                    if matches!(tag, TagEnd::Link | TagEnd::Image) {
                        wiki = None;
                    }
                    if matches!(tag, TagEnd::Strikethrough) {
                        strike = strike.saturating_sub(1);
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
                    leaves.push_back(Leaf {
                        bytes,
                        block,
                        wiki: wiki.clone(),
                        strike: strike > 0,
                    });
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

    /// The source bytes of the next leaf, which renders as `value`, and what it sits in.
    fn take(&mut self, value: &str) -> (Range<usize>, Option<Leaf>) {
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
            return (self.end..self.end, None);
        };
        let mut bytes = leaf.bytes.clone();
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
        (bytes, Some(leaf))
    }

    /// The lines of a code block's `content`, each with where it sits in the source (after its
    /// indentation, which an indented block strips), so a caret k characters into a line lands
    /// k characters into its source. Takes every leaf of the block, which an indented block
    /// splits into one per line, so none is left for the next block.
    fn take_code(&mut self, content: &str) -> Vec<(String, (u32, u32))> {
        let Some(first) = self.leaves.pop_front() else {
            let at = self.range(&(self.end..self.end));
            return vec![(content.to_owned(), at)];
        };
        let mut bytes = first.bytes;
        while let Some(next) = self.leaves.front().filter(|next| next.block == first.block) {
            bytes.end = next.bytes.end.max(bytes.end);
            self.leaves.pop_front();
        }
        self.end = first.block.end;
        let mut lines = Vec::new();
        let mut cursor = bytes.start;
        let pieces: Vec<&str> = if content.is_empty() {
            vec![""]
        } else {
            content.split_inclusive('\n').collect()
        };
        for piece in pieces {
            // The source line the cursor is on ends with the piece: what comes before it is
            // indentation or a quote marker.
            let rest = self.text.get(cursor..).unwrap_or_default();
            let line_end = rest.find('\n').map_or(self.text.len(), |at| {
                cursor.saturating_add(at).saturating_add(1)
            });
            let line = self.text.get(cursor..line_end).unwrap_or_default();
            let start = if words(line).ends_with(words(piece)) {
                cursor
                    .saturating_add(words(line).len())
                    .saturating_sub(words(piece).len())
            } else {
                cursor
            };
            let end = line_end.min(start.saturating_add(piece.len()));
            lines.push((piece.to_owned(), self.range(&(start..end))));
            cursor = line_end;
        }
        lines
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
            let (bytes, leaf) = self.take(text);
            if let Some(leaf) = leaf {
                span.wiki = leaf.wiki;
                span.span.strikethrough |= leaf.strike;
            }
            let plain = matches!(inline, MarkdownInline::Text(_)) && span.link.is_none();
            // Literal text only: an entity or an escape has a wider source than its text.
            if plain && text.contains('#') && self.text.get(bytes.clone()) == Some(text) {
                self.tags(&bytes, &span, spans);
                continue;
            }
            (span.span.source_start, span.span.source_end) = self.range(&bytes);
            text.clone_into(&mut span.span.text);
            spans.push(span);
        }
    }

    /// The text at `bytes` (literal source) as runs, each `#tag` its own.
    fn tags(&self, bytes: &Range<usize>, style: &Draft, spans: &mut Vec<Draft>) {
        let mut push = |range: Range<usize>, tag: bool| {
            if range.is_empty() {
                return;
            }
            let mut span = style.clone();
            span.tag = tag;
            (span.span.source_start, span.span.source_end) = self.range(&range);
            self.text
                .get(range)
                .unwrap_or_default()
                .clone_into(&mut span.span.text);
            spans.push(span);
        };
        let mut from = bytes.start;
        let mut at = bytes.start;
        while let Some(found) = self
            .text
            .get(at..bytes.end)
            .and_then(|rest| rest.find('#'))
            .map(|found| at.saturating_add(found))
        {
            match tag_end(self.text, found).map(|end| end.min(bytes.end)) {
                Some(end) => {
                    push(from..found, false);
                    push(found..end, true);
                    from = end;
                    at = end;
                }
                None => at = found.saturating_add(1),
            }
        }
        push(from..bytes.end, false);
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
                    for (line, (source_start, source_end)) in self.take_code(content) {
                        let mut code = style.clone();
                        code.span.text = line;
                        code.span.code = true;
                        code.span.source_start = source_start;
                        code.span.source_end = source_end;
                        spans.push(code);
                    }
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

/// What a URL handed to `render`'s `resolve` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A link, or a wiki embed (`![[map.png]]`).
    Link,
    /// A Markdown image (`![alt](map.png)`): read from the note's folder first.
    Image,
}

/// The span of `draft` with its link resolved: its role, and the file an image shows.
fn resolved(draft: &Draft, resolve: &mut dyn FnMut(&str, Target) -> Option<String>) -> ReaderSpan {
    let mut span = draft.span.clone();
    let wiki = draft.wiki.is_some();
    let target = if draft.image && !wiki {
        Target::Image
    } else {
        Target::Link
    };
    let file = draft.link.as_deref().and_then(|url| resolve(url, target));
    span.role = match (draft.image, wiki, &draft.link) {
        (true, _, _) => SpanRole::Image,
        (false, _, None) if draft.tag => SpanRole::Tag,
        (false, _, None) => SpanRole::Text,
        (false, true, Some(_)) if file.is_some() => SpanRole::Wikilink,
        (false, true, Some(_)) => SpanRole::UnresolvedWikilink,
        (false, false, Some(_)) => SpanRole::Link,
    };
    if draft.image {
        // An image that is no file of the vault shows the target its author wrote, a muted
        // placeholder in both shells (iOS design: "a missing image shows its path"), never
        // nothing.
        if file.is_none()
            && let Some(authored) = draft.wiki.as_ref().or(draft.link.as_ref())
        {
            span.text.clone_from(authored);
        }
        span.file = file;
    }
    span
}

/// Renders `text`. `resolve` gives the vault-relative file a link leads to, if any: wiki links
/// that lead nowhere are drawn unresolved, and images show their file.
pub fn render(text: &str, resolve: &mut dyn FnMut(&str, Target) -> Option<String>) -> Rendered {
    let document = parse_markdown(text);
    let mut rendered = Rendered::default();
    let body = if let Some(frontmatter) = document.frontmatter
        && let Some(end) = text.find("\n---")
    {
        let length = end.saturating_add(4);
        let raw = text.get(..length).unwrap_or_default();
        if frontmatter.error.is_some() {
            // Between the fences, as written.
            rendered.view.properties_source = text
                .get(3..end)
                .map(|yaml| yaml.trim_start_matches(['\r', '\n']).to_owned());
        }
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
        let mut link_texts = Vec::with_capacity(spans.len());
        for draft in spans {
            let mut span = resolved(&draft, &mut *resolve);
            span.source_start = span.source_start.saturating_add(base);
            span.source_end = span.source_end.saturating_add(base);
            // An image is not followed as a link: a tap shows its file (`Rendered::image`).
            let followed = draft.link.is_some() && !draft.image;
            links.push(draft.link.filter(|_| followed));
            link_texts.push(draft.wiki.filter(|_| followed));
            block.spans.push(span);
        }
        rendered.links.push(links);
        rendered.link_texts.push(link_texts);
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
        let mut resolve = |url: &str, _| match url {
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
        let text = "---\ntitle: T\ntags: [a]\n---\n# Heading é\n\nPara *one* and `code`.\n\n```rust\nfn main() {}\n```\n\n```\nlet x = 1;\n\n  let y = 2;\n```\n\n    indented a\n    indented b\n\n        deeper c\n\nAfter indented.\n\n- tight one\n- tight two\n\nBetween.\n\n- loose one\n\n- loose two\n\n1. first\n\n   second para\n2. next 😀\n\n> quoted\n> more\n\n> > deep\n\n| A | B |\n|---|---|\n| x | 😀 |\n\n- [ ] task\n\n      code in a list\n\n***\n\n## Tail\n\nLast words.\n";
        let rendered = render(text, &mut |_, _| None);
        let mut last_end = 0_u32;
        let mut seen = Vec::new();
        for block in &rendered.view.blocks {
            for span in block.spans.iter().filter(|span| !span.text.is_empty()) {
                let source = utf16(text, span.source_start, span.source_end);
                // A code block has a span per line, after its indentation (S2 review, bug 5).
                assert_eq!(source, span.text, "{block:?}");
                assert!(span.source_start >= last_end, "{span:?} reaches back");
                last_end = span.source_end;
                seen.push(span.text.clone());
            }
        }
        for expected in [
            "Heading é",
            "fn main() {}",
            "let x = 1;\n",
            "  let y = 2;",
            "indented b\n",
            "    deeper c",
            "After indented.",
            "loose two",
            "second para",
            "deep",
            "😀",
            "code in a list",
            "Last words.",
        ] {
            assert!(
                seen.iter().any(|text| text == expected),
                "{expected:?} not in {seen:?}"
            );
        }
    }

    /// S2 review, bug 1: tasks separated by blank lines (a loose list) keep their checkboxes, and
    /// each names its own marker, so a tap toggles the right one.
    #[test]
    fn tasks_of_a_loose_list_keep_their_checkboxes() {
        let text =
            "Intro.\n\n- [ ] Call the shop\n\n- [x] Pay rent\n\n  More about rent.\n\n- plain\n";
        let rendered = render(text, &mut |_, _| None);
        let mark = |task: &str| text.find(task).map(|at| at.saturating_add(1));
        let items: Vec<(ReaderBlockKind, Option<bool>)> = rendered
            .view
            .blocks
            .iter()
            .map(|block| (block.kind, block.task))
            .collect();
        assert_eq!(
            items,
            [
                (ReaderBlockKind::Paragraph, None),
                (ReaderBlockKind::ListItem, Some(false)),
                (ReaderBlockKind::ListItem, Some(true)),
                (ReaderBlockKind::Paragraph, None),
                (ReaderBlockKind::ListItem, None),
            ]
        );
        assert_eq!(
            rendered.task(1).map(|(at, checked)| (Some(at), checked)),
            Some((mark("[ ] Call"), false))
        );
        assert_eq!(
            rendered.task(2).map(|(at, checked)| (Some(at), checked)),
            Some((mark("[x] Pay"), true))
        );
        assert_eq!(rendered.task(4), None);
    }

    /// S2 review, bug 3: an image inside a paragraph of text is an image span the shells draw,
    /// with its file and its index for taps.
    #[test]
    fn an_image_inside_text_is_an_image_span() {
        let image = "examples/bases/notes/covers/deep-work.png";
        let text = format!("Cover: ![]({image}) and more.\n");
        let rendered = render(&text, &mut |url, _| Some(url.to_owned()));
        let block = &rendered.view.blocks[0];
        assert_eq!(block.kind, ReaderBlockKind::Paragraph);
        let roles: Vec<SpanRole> = block.spans.iter().map(|span| span.role).collect();
        assert_eq!(roles, [SpanRole::Text, SpanRole::Image, SpanRole::Text]);
        assert_eq!(rendered.image(0, 1), Some(image));
    }

    /// S2I review: a missing image, Markdown or wiki embed, with or without alternative text,
    /// shows the target its author wrote; a found one keeps its alternative text.
    #[test]
    fn a_missing_image_shows_its_target() {
        let text = "![](gone.png)\n\nSee ![Route map](maps/route%20map.png) here.\n\n![[lost.png]]\n\n![Found](found.png)\n";
        let rendered = render(text, &mut |url, _| {
            (url == "found.png").then(|| "img/found.png".to_owned())
        });
        let images: Vec<(&str, Option<&str>)> = rendered
            .view
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .filter(|span| span.role == SpanRole::Image)
            .map(|span| (span.text.as_str(), span.file.as_deref()))
            .collect();
        assert_eq!(
            images,
            [
                ("gone.png", None),
                ("maps/route%20map.png", None),
                ("lost.png", None),
                ("Found", Some("img/found.png")),
            ]
        );
    }

    /// S2 review, bug 5: two taps k characters into any line of a code block, indented or fenced,
    /// put the caret k characters into that line's source.
    #[test]
    fn each_code_line_starts_where_its_source_does() {
        let text = "Intro.\n\n    let a = 1;\n    let b = 2;\n\n```\nfn c() {}\n  fn d() {}\n```\n";
        let rendered = render(text, &mut |_, _| None);
        let at = |needle: &str| {
            text.find(needle)
                .and_then(|at| u32::try_from(at).ok())
                .unwrap_or(u32::MAX)
        };
        for needle in ["let a", "let b", "fn c", "  fn d"] {
            let span = rendered
                .view
                .blocks
                .iter()
                .filter(|block| block.kind == ReaderBlockKind::Code)
                .flat_map(|block| &block.spans)
                .find(|span| span.text.starts_with(needle));
            assert_eq!(
                span.map(|span| span.source_start),
                Some(at(needle)),
                "{needle}"
            );
        }
        // Line 2 of the indented block: `b` sits 4 characters in.
        let b = rendered.view.blocks[1]
            .spans
            .iter()
            .find(|span| span.text.starts_with("let b"))
            .map(|span| span.source_start.saturating_add(4));
        assert_eq!(b, Some(at("b = 2")));
    }

    /// S2 review, bug 6: struck text and tags keep their look.
    #[test]
    fn strikethrough_and_tags_keep_their_look() {
        let text = "~~Friday~~ Monday #planning, #a/b-c and a#not `#code` **#bold**.\n";
        let rendered = render(text, &mut |_, _| None);
        let spans: Vec<(&str, SpanRole, bool)> = rendered.view.blocks[0]
            .spans
            .iter()
            .map(|span| (span.text.as_str(), span.role, span.strikethrough))
            .collect();
        assert_eq!(
            spans,
            [
                ("Friday", SpanRole::Text, true),
                (" Monday ", SpanRole::Text, false),
                ("#planning", SpanRole::Tag, false),
                (", ", SpanRole::Text, false),
                ("#a/b-c", SpanRole::Tag, false),
                (" and a#not ", SpanRole::Text, false),
                ("#code", SpanRole::Text, false),
                (" ", SpanRole::Text, false),
                ("#bold", SpanRole::Tag, false),
                (".", SpanRole::Text, false),
            ]
        );
        for span in &rendered.view.blocks[0].spans {
            assert_eq!(utf16(text, span.source_start, span.source_end), span.text);
        }
    }

    /// S2 review, bug 7: a wiki link is followed by its encoded target, but shown and copied as
    /// written.
    #[test]
    fn a_wiki_link_keeps_its_target_as_written() {
        let text = "See [[My Note|notes]] and [site](https://example.com/a b).\n";
        let rendered = render(text, &mut |_, _| None);
        assert_eq!(rendered.link(0, 1), Some("My%20Note"));
        assert_eq!(rendered.link_text(0, 1), Some("My Note"));
        assert_eq!(rendered.link_text(0, 0), None);
    }

    /// S2 review, bug 8: front matter that cannot be read is shown as written, beside the error.
    #[test]
    fn unreadable_front_matter_is_kept_as_written() {
        let text = "---\nd:\n 1. a\n 1. b\nloose text\n---\nBody\n";
        let rendered = render(text, &mut |_, _| None);
        assert!(rendered.view.properties_error.is_some());
        assert_eq!(
            rendered.view.properties_source.as_deref(),
            Some("d:\n 1. a\n 1. b\nloose text")
        );
        let fine = render("---\na: b\n---\nBody\n", &mut |_, _| None);
        assert_eq!(fine.view.properties_source, None);
    }

    #[test]
    fn an_empty_note_has_no_blocks() {
        let rendered = render("", &mut |_, _| None);
        assert!(rendered.view.blocks.is_empty() && rendered.view.properties.is_empty());
    }
}
