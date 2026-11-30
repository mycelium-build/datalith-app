//! Core owns Markdown interpretation. A second, offset-preserving `CommonMark` pass over the
//! unmodified source locates its leaves (core expands wiki links before building its AST).
use std::collections::VecDeque;
use std::ops::Range;

use datalith_core::markdown::{FrontmatterValue, MarkdownBlock, MarkdownInline, parse_markdown};
use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::{TextRange, units};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum BlockKind {
    Heading,
    #[default]
    Paragraph,
    ListItem,
    Code,
    Rule,
    Table,
    Image,
    Frontmatter,
}

#[derive(Clone, Default, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent composable text attributes in the Swift ABI"
)]
pub struct InlineSpan {
    pub text: String,
    pub source: TextRange,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub target: Option<String>,
    pub wiki: bool,
    pub image: bool,
    pub row: u32,
    pub column: u32,
}

#[derive(uniffi::Record)]
pub struct NoteProperty {
    pub key: String,
    pub source_offset: u64,
    pub values: Vec<PropertyValue>,
}

#[derive(uniffi::Enum)]
pub enum PropertyValue {
    Text { text: String },
    Boolean { checked: bool },
    Link { label: String, target: String },
}

#[derive(Default, uniffi::Record)]
pub struct Block {
    pub kind: BlockKind,
    pub source: TextRange,
    pub spans: Vec<InlineSpan>,
    pub level: u32,
    pub quote_depth: u32,
    pub number: Option<u64>,
    pub task: Option<bool>,
    pub properties: Vec<NoteProperty>,
    pub property_error: Option<String>,
}

struct Leaf {
    bytes: Range<usize>,
    block: Range<usize>,
    wiki: bool,
}

struct Positions<'a> {
    text: &'a str,
    offsets: Vec<u64>,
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
                    if matches!(
                        tag,
                        pulldown_cmark::TagEnd::Link | pulldown_cmark::TagEnd::Image
                    ) {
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
        let mut offset = 0_u64;
        for ch in text.chars() {
            offsets.extend(std::iter::repeat_n(offset, ch.len_utf8()));
            offset = offset.saturating_add(u64::try_from(ch.len_utf16()).unwrap_or_default());
        }
        offsets.push(offset);
        Self {
            text,
            offsets,
            leaves,
            end: 0,
        }
    }

    fn range(&self, bytes: Range<usize>) -> TextRange {
        let location = self.offsets.get(bytes.start).copied().unwrap_or_default();
        let end = self.offsets.get(bytes.end).copied().unwrap_or(location);
        TextRange {
            location,
            length: end.saturating_sub(location),
        }
    }

    fn take(&mut self, value: &str) -> (TextRange, bool) {
        // Core splits a decreasing quote depth into separate blocks, which removes the
        // soft break that CommonMark emits between them in the original document.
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
            return (self.range(self.end..self.end), false);
        };
        let mut bytes = leaf.bytes;
        self.end = leaf.block.end;
        // A code event includes backticks. A fenced code block can span several text events.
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
        (self.range(bytes), leaf.wiki)
    }

    fn inlines(
        &mut self,
        values: &[MarkdownInline],
        style: &InlineSpan,
        spans: &mut Vec<InlineSpan>,
    ) {
        for inline in values {
            let mut span = style.clone();
            let text = match inline {
                MarkdownInline::Strong(children) => {
                    span.bold = true;
                    self.inlines(children, &span, spans);
                    continue;
                }
                MarkdownInline::Emphasis(children) => {
                    span.italic = true;
                    self.inlines(children, &span, spans);
                    continue;
                }
                MarkdownInline::Link { url, content } => {
                    span.target = Some(url.clone());
                    self.inlines(content, &span, spans);
                    continue;
                }
                MarkdownInline::Image { url, alt } => {
                    span.image = true;
                    span.target = Some(url.clone());
                    alt
                }
                MarkdownInline::Code(text) => {
                    span.code = true;
                    text
                }
                MarkdownInline::Text(text) => text,
                MarkdownInline::Break => "\n",
            };
            (span.source, span.wiki) = self.take(text);
            text.clone_into(&mut span.text);
            spans.push(span);
        }
    }

    fn table(
        &mut self,
        headers: &[Vec<MarkdownInline>],
        rows: &[Vec<Vec<MarkdownInline>>],
        start: usize,
        spans: &mut Vec<InlineSpan>,
    ) {
        for (i, cells) in std::iter::once(headers)
            .chain(rows.iter().map(Vec::as_slice))
            .enumerate()
        {
            for (j, cell) in cells.iter().enumerate() {
                let cell_style = InlineSpan {
                    bold: i == 0,
                    row: u32::try_from(i).unwrap_or_default(),
                    column: u32::try_from(j).unwrap_or_default(),
                    ..InlineSpan::default()
                };
                let before = spans.len();
                self.inlines(cell, &cell_style, spans);
                if spans.len() == before {
                    spans.push(InlineSpan {
                        source: self.range(start..start),
                        ..cell_style
                    });
                }
            }
        }
    }

    fn blocks(
        &mut self,
        blocks: &[MarkdownBlock],
        depth: u32,
        quote: u32,
        output: &mut Vec<Block>,
    ) {
        for block in blocks {
            let mut row = Block {
                quote_depth: quote,
                ..Block::default()
            };
            let start = self
                .leaves
                .front()
                .map_or(self.end, |leaf| leaf.block.start);
            let style = InlineSpan::default();
            match block {
                MarkdownBlock::Heading { level, content } => {
                    row.kind = BlockKind::Heading;
                    row.level = *level;
                    if content.is_empty() {
                        self.take("");
                    }
                    self.inlines(content, &style, &mut row.spans);
                }
                MarkdownBlock::Paragraph(content) => {
                    self.inlines(content, &style, &mut row.spans);
                    if matches!(row.spans.as_slice(), [span] if span.image) {
                        row.kind = BlockKind::Image;
                    }
                }
                MarkdownBlock::List { start, items } => {
                    for (index, item) in items.iter().enumerate() {
                        let first = output.len();
                        let number = start
                            .map(|n| n.saturating_add(u64::try_from(index).unwrap_or_default()));
                        self.blocks(&item.blocks, depth.saturating_add(1), quote, output);
                        if let Some(head) = output.get_mut(first) {
                            head.kind = BlockKind::ListItem;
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
                    row.kind = BlockKind::Code;
                    let (source, _) = self.take(content);
                    row.spans.push(InlineSpan {
                        source,
                        text: content.clone(),
                        code: true,
                        ..style
                    });
                }
                MarkdownBlock::Rule => {
                    row.kind = BlockKind::Rule;
                    self.take("");
                }
                MarkdownBlock::Table { headers, rows } => {
                    row.kind = BlockKind::Table;
                    self.table(headers, rows, start, &mut row.spans);
                }
            }
            row.source = self.range(start..self.end);
            output.push(row);
        }
    }
}

// The shared parser supplies typed values but no locations. Map a row back to
// its YAML key line for tap-to-edit, falling back to the frontmatter opening.
fn property_offset(raw: &str, key: &str) -> u64 {
    let double_quoted = format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""));
    let single_quoted = format!("'{}'", key.replace('\'', "''"));
    let mut offset = 0_u64;
    let mut best = None;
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

#[must_use]
#[uniffi::export]
pub fn render_markdown(text: &str) -> Vec<Block> {
    let doc = parse_markdown(text);
    let mut result = Vec::new();
    let body = if let Some(frontmatter) = doc.frontmatter
        && let Some(end) = text.find("\n---")
    {
        let length = end.saturating_add(4);
        let raw = text.get(..length).unwrap_or_default();
        let source = TextRange {
            location: 0,
            length: units(raw),
        };
        result.push(Block {
            kind: BlockKind::Frontmatter,
            property_error: frontmatter.error,
            properties: frontmatter
                .properties
                .into_iter()
                .map(|property| NoteProperty {
                    source_offset: property_offset(raw, &property.key),
                    key: property.key,
                    values: property
                        .values
                        .into_iter()
                        .map(|value| match value {
                            FrontmatterValue::Text(text) => PropertyValue::Text { text },
                            FrontmatterValue::Boolean(checked) => {
                                PropertyValue::Boolean { checked }
                            }
                            FrontmatterValue::Link { label, target } => {
                                PropertyValue::Link { label, target }
                            }
                        })
                        .collect(),
                })
                .collect(),
            source,
            spans: vec![InlineSpan {
                text: raw.into(),
                source,
                ..InlineSpan::default()
            }],
            ..Block::default()
        });
        text.get(length..).unwrap_or_default()
    } else {
        text
    };
    let base = units(
        text.get(..text.len().saturating_sub(body.len()))
            .unwrap_or_default(),
    );
    let first = result.len();
    Positions::new(body).blocks(&doc.blocks, 0, 0, &mut result);
    for block in result.iter_mut().skip(first) {
        block.source.location = block.source.location.saturating_add(base);
        for span in &mut block.spans {
            span.source.location = span.source.location.saturating_add(base);
        }
    }
    result
}
