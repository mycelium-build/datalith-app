use datalith_core::markdown::source::body_start;
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct SourceRange {
    pub start: i32,
    pub end: i32,
}

/// Map parser byte offsets to Android String indices once per document.
pub struct Offsets(Vec<i32>);
impl Offsets {
    pub fn new(source: &str) -> Self {
        let mut offsets = Vec::with_capacity(source.len() + 1);
        let mut utf16 = 0;
        for c in source.chars() {
            offsets.extend(std::iter::repeat_n(utf16, c.len_utf8()));
            utf16 += c.len_utf16() as i32;
        }
        offsets.push(utf16);
        Self(offsets)
    }
    pub fn range(&self, range: Range<usize>) -> SourceRange {
        SourceRange {
            start: self.0[range.start],
            end: self.0[range.end],
        }
    }
}

#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum BlockKind {
    Heading,
    Paragraph,
    ListItem,
    Quote,
    Code,
    Table,
    Rule,
    Image,
    Properties,
    InvalidProperties,
}
#[derive(Clone, uniffi::Record)]
pub struct Span {
    pub text: String,
    pub range: SourceRange,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub tag: bool,
    pub url: Option<String>,
    pub wiki_target: Option<String>,
    pub resolved: bool,
}
#[derive(uniffi::Record)]
pub struct Block {
    pub kind: BlockKind,
    pub range: SourceRange,
    pub level: i32,
    pub ordinal: Option<i64>,
    pub checked: Option<bool>,
    pub checkbox_offset: Option<i32>,
    pub language: Option<String>,
    pub rows: Vec<Vec<i32>>,
    pub image_path: Option<String>,
    pub spans: Vec<Span>,
}
impl Block {
    fn new(kind: BlockKind, range: SourceRange) -> Self {
        Self {
            kind,
            range,
            level: 0,
            ordinal: None,
            checked: None,
            checkbox_offset: None,
            language: None,
            rows: vec![],
            image_path: None,
            spans: vec![],
        }
    }
}
#[derive(Default)]
struct Style {
    bold: usize,
    italic: usize,
    strike: usize,
    url: Option<String>,
    wiki: Option<String>,
}

impl Style {
    fn span(&self, text: &str, range: SourceRange, code: bool, tag: bool) -> Span {
        Span {
            text: text.to_owned(),
            range,
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            tag,
            url: self.url.clone(),
            wiki_target: self.wiki.clone(),
            resolved: false,
        }
    }
}

pub fn render(source: &str) -> Vec<Block> {
    let offsets = Offsets::new(source);
    let base = body_start(source);
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_TABLES
        | Options::ENABLE_WIKILINKS;
    let mut blocks: Vec<Block> = Vec::new();
    let mut style = Style::default();
    if base > 0 {
        use datalith_core::markdown::{FrontmatterValue, parse_markdown};
        let raw = &source[..base];
        if let Some(properties) = parse_markdown(raw).frontmatter {
            let range = offsets.range(0..base);
            let mut block = Block::new(BlockKind::Properties, range);
            if properties.error.is_some() {
                block.kind = BlockKind::InvalidProperties;
                block.spans.push(style.span(raw, range, true, false));
            } else {
                for property in properties.properties {
                    let values = property
                        .values
                        .into_iter()
                        .map(|value| match value {
                            FrontmatterValue::Boolean(v) => v.to_string(),
                            FrontmatterValue::Link { label, .. } => label,
                            FrontmatterValue::Text(v) => v,
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    block
                        .spans
                        .push(style.span(&property.key, range, false, false));
                    block.spans.push(style.span(&values, range, false, false));
                }
            }
            blocks.push(block);
        }
    }
    let mut lists = Vec::new();
    let mut quotes = 0;
    let mut table = false;
    for (event, bytes) in Parser::new_ext(&source[base..], options).into_offset_iter() {
        let bytes = base + bytes.start..base + bytes.end;
        let range = offsets.range(bytes.clone());
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let mut block = Block::new(BlockKind::Heading, range);
                block.level = level as i32;
                blocks.push(block);
            }
            Event::Start(Tag::Paragraph) => {
                if lists.is_empty()
                    || blocks
                        .last()
                        .is_none_or(|b| b.kind != BlockKind::ListItem || !b.spans.is_empty())
                {
                    blocks.push(Block::new(
                        if quotes > 0 {
                            BlockKind::Quote
                        } else {
                            BlockKind::Paragraph
                        },
                        range,
                    ));
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quotes += 1,
            Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
            Event::Start(Tag::List(start)) => lists.push(start),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                let mut block = Block::new(BlockKind::ListItem, range);
                block.level = lists.len() as i32;
                if let Some(Some(n)) = lists.last_mut() {
                    block.ordinal = i64::try_from(*n).ok();
                    *n = n.saturating_add(1);
                }
                blocks.push(block);
            }
            Event::TaskListMarker(checked) => {
                if let Some(block) = blocks.last_mut() {
                    block.checked = Some(checked);
                    block.checkbox_offset = Some(range.start + 1);
                }
            }
            Event::Rule => blocks.push(Block::new(BlockKind::Rule, range)),
            Event::Start(Tag::CodeBlock(kind)) => {
                let mut block = Block::new(BlockKind::Code, range);
                if let CodeBlockKind::Fenced(lang) = kind {
                    block.language = Some(lang.into_string());
                }
                blocks.push(block);
            }
            Event::Start(Tag::Table(_)) => {
                table = true;
                blocks.push(Block::new(BlockKind::Table, range));
            }
            Event::End(TagEnd::Table) => table = false,
            Event::Start(Tag::TableRow | Tag::TableHead) => {
                if let Some(block) = blocks.last_mut() {
                    block.rows.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) if table => {
                if let Some(block) = blocks.last_mut()
                    && let Some(row) = block.rows.last_mut()
                {
                    row.push(block.spans.len() as i32);
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                if blocks
                    .last()
                    .is_some_and(|b| b.spans.is_empty() && b.kind == BlockKind::Paragraph)
                {
                    blocks.pop();
                }
                let mut image = Block::new(BlockKind::Image, range);
                image.image_path = Some(dest_url.to_string());
                blocks.push(image);
                style.url = Some(dest_url.into_string());
            }
            Event::Start(Tag::Strong) => style.bold += 1,
            Event::End(TagEnd::Strong) => style.bold -= 1,
            Event::Start(Tag::Emphasis) => style.italic += 1,
            Event::End(TagEnd::Emphasis) => style.italic -= 1,
            Event::Start(Tag::Strikethrough) => style.strike += 1,
            Event::End(TagEnd::Strikethrough) => style.strike -= 1,
            Event::Start(Tag::Link {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            }) => style.wiki = Some(datalith_core::links::normalized_target(&dest_url)),
            Event::Start(Tag::Link { dest_url, .. }) => style.url = Some(dest_url.into_string()),
            Event::End(TagEnd::Link | TagEnd::Image) => {
                style.wiki = None;
                style.url = None;
            }
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                if blocks.is_empty() {
                    blocks.push(Block::new(BlockKind::Paragraph, range));
                }
                let block = blocks.last_mut().unwrap();
                // Only split literal text. Decoded entities and backslash escapes have wider source ranges.
                if text.contains('#')
                    && source[bytes.clone()] == *text
                    && block.kind != BlockKind::Code
                {
                    let mut pos = bytes.start;
                    for word in text.split_inclusive(char::is_whitespace) {
                        let end = pos + word.len();
                        let tag = word
                            .strip_prefix('#')
                            .is_some_and(|s| s.starts_with(char::is_alphanumeric));
                        block
                            .spans
                            .push(style.span(word, offsets.range(pos..end), false, tag));
                        pos = end;
                    }
                } else {
                    block.spans.push(style.span(
                        &text,
                        range,
                        block.kind == BlockKind::Code,
                        false,
                    ));
                }
            }
            Event::Code(text) => {
                if let Some(block) = blocks.last_mut() {
                    let start = source[bytes.clone()]
                        .find(text.as_ref())
                        .map(|i| bytes.start + i);
                    let content = start.map_or(range, |i| offsets.range(i..i + text.len()));
                    block.spans.push(style.span(&text, content, true, false));
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(block) = blocks.last_mut() {
                    block.spans.push(style.span("\n", range, false, false));
                }
            }
            _ => {}
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_offsets_include_frontmatter_and_surrogates() {
        let source = "---\na: b\n---\n# 🦀 **bold** [[Search|find]]\n\n- [ ] hi";
        let rendered = render(source);
        assert_eq!(rendered[0].spans[0].text, "a");
        let blocks = &rendered[1..];
        let units: Vec<_> = source.encode_utf16().collect();
        let extract =
            |r: SourceRange| String::from_utf16(&units[r.start as usize..r.end as usize]).unwrap();
        assert!(extract(blocks[0].range).starts_with("# 🦀"));
        for span in &blocks[0].spans {
            assert_eq!(extract(span.range), span.text);
        }
        assert!(blocks[0].spans.iter().any(|s| s.bold && s.text == "bold"));
        assert!(
            blocks[0]
                .spans
                .iter()
                .any(|s| s.wiki_target.as_deref() == Some("Search") && s.text == "find")
        );
        assert_eq!(blocks[1].checked, Some(false));
        assert_eq!(units[blocks[1].checkbox_offset.unwrap() as usize], 32);
    }
}
