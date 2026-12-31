mod blockquote;
pub mod editing;
mod footnotes;
mod frontmatter;
mod links;
mod parse;

pub use self::frontmatter::{
    Frontmatter, FrontmatterValue, SIGNAL_FRONTMATTER_KEYS, build_note_document,
    extract_frontmatter, extract_signal_metadata, parse_frontmatter,
};
pub use footnotes::Footnote;
pub use frontmatter::{PropertyValue, TypedProperty};
pub use links::{find_link_at_offset, heading_anchor, is_external_url};

#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownDocument {
    pub frontmatter: Option<Frontmatter>,
    pub blocks: Vec<MarkdownBlock>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownBlock {
    Heading {
        level: u32,
        content: Vec<MarkdownInline>,
    },
    Paragraph(Vec<MarkdownInline>),
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    BlockQuote(Vec<Self>),
    Table {
        headers: Vec<Vec<MarkdownInline>>,
        rows: Vec<Vec<Vec<MarkdownInline>>>,
    },
    Code {
        language: Option<String>,
        content: String,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<MarkdownBlock>,
}

/// List indentation follows parsed items, independently of intervening quotes.
/// The reader supplies the checkbox with its own source coordinates.
#[derive(Debug, Default)]
pub struct ListLayout<T> {
    pub depth: u32,
    pub prefix: String,
    pub checkbox: Option<T>,
}

impl<T> ListLayout<T> {
    #[must_use]
    pub fn item(&self, start: Option<u64>, index: usize, checkbox: Option<T>) -> Self {
        let prefix = start.map_or_else(
            || "•".to_owned(),
            |first| {
                let number = first.saturating_add(u64::try_from(index).unwrap_or(u64::MAX));
                format!("{number}.")
            },
        );
        Self {
            depth: self.depth.saturating_add(1),
            prefix,
            checkbox,
        }
    }

    /// Only the first rendered block carries the marker, even in a loose list.
    #[must_use]
    pub fn row(&mut self) -> Self {
        Self {
            depth: self.depth,
            prefix: std::mem::take(&mut self.prefix),
            checkbox: self.checkbox.take(),
        }
    }
}

#[test]
fn list_markers_belong_to_one_row_and_numbering_resumes_after_children() {
    let root = ListLayout::default();
    let mut parent = root.item(Some(7), 0, Some(false));
    let first = parent.row();
    assert_eq!(
        (first.depth, first.prefix.as_str(), first.checkbox),
        (1, "7.", Some(false))
    );
    let child = parent.item(None, 0, Some(true));
    assert_eq!(
        (child.depth, child.prefix.as_str(), child.checkbox),
        (2, "•", Some(true))
    );
    let next = parent.row();
    assert_eq!(
        (next.depth, next.prefix.as_str(), next.checkbox),
        (1, "", None)
    );
    assert_eq!(root.item(Some(7), 1, None).prefix, "8.");
    assert_eq!(child.item(Some(0), 0, None).prefix, "0.");
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownInline {
    Text(String),
    Strong(Vec<Self>),
    Emphasis(Vec<Self>),
    Code(String),
    Link { url: String, content: Vec<Self> },
    Image { url: String, alt: String },
    Break,
}

#[must_use]
pub fn parse_markdown(text: &str) -> MarkdownDocument {
    let (frontmatter, body) = frontmatter::extract_frontmatter(text);
    MarkdownDocument {
        frontmatter: frontmatter.map(|content| frontmatter::parse_frontmatter(&content)),
        blocks: body_blocks(&body, None),
    }
}

/// Byte boundaries immediately after preprocessing edits, in output and input order.
#[derive(Default)]
struct Offsets(Vec<(usize, usize)>);

impl Offsets {
    fn record(&mut self, out: usize, input: usize) {
        self.0.push((out, input));
    }

    fn original(&self, byte: usize) -> usize {
        let n = self.0.partition_point(|(out, _)| *out <= byte);
        let input = self
            .0
            .get(..n)
            .and_then(|v| v.last())
            .map_or(byte, |(out, input)| {
                input.saturating_add(byte.saturating_sub(*out))
            });
        // Inserted quote markers and generated link destinations have no
        // source bytes of their own. Never cross the next original boundary.
        self.0.get(n).map_or(input, |(_, next)| input.min(*next))
    }
}

#[derive(Default)]
pub struct SourcePositions {
    /// Original byte ranges in reader order, including list items as blocks.
    pub blocks: Vec<std::ops::Range<usize>>,
    pub spans: Vec<std::ops::Range<usize>>,
    pub cells: Vec<std::ops::Range<usize>>,
    /// Numbered references and definition labels by span index in reading order.
    pub footnotes: std::collections::HashMap<usize, Footnote>,
    /// Original byte offset of the opening bracket, one slot per list item in preorder.
    pub markers: Vec<Option<usize>>,
    /// Link and media destinations in preorder, with their original wiki syntax flag.
    pub targets: Vec<(String, bool)>,
}

pub struct PositionedNote {
    pub properties: Vec<TypedProperty>,
    pub error: Option<String>,
    pub blocks: Vec<MarkdownBlock>,
    pub positions: SourcePositions,
}

#[must_use]
pub fn positioned_note(text: &str) -> PositionedNote {
    let (frontmatter, body) = extract_frontmatter(text);
    let mut positions = SourcePositions::default();
    let blocks = body_blocks(&body, Some(&mut positions));
    let prefix = text.len().saturating_sub(body.len());
    for offset in positions.markers.iter_mut().flatten() {
        *offset = offset.saturating_add(prefix);
    }
    for range in positions
        .blocks
        .iter_mut()
        .chain(&mut positions.spans)
        .chain(&mut positions.cells)
    {
        range.start = range.start.saturating_add(prefix);
        range.end = range.end.saturating_add(prefix);
    }
    let properties =
        frontmatter.map_or_else(|| Ok(Vec::new()), |s| frontmatter::typed_properties(&s));
    let (properties, error) = match properties {
        Ok(values) => (values, None),
        Err(message) => (Vec::new(), Some(message)),
    };
    PositionedNote {
        properties,
        error,
        blocks,
        positions,
    }
}

fn options() -> pulldown_cmark::Options {
    pulldown_cmark::Options::ENABLE_STRIKETHROUGH
        | pulldown_cmark::Options::ENABLE_TABLES
        | pulldown_cmark::Options::ENABLE_TASKLISTS
        | pulldown_cmark::Options::ENABLE_FOOTNOTES
}

fn body_blocks(body: &str, mut positions: Option<&mut SourcePositions>) -> Vec<MarkdownBlock> {
    use pulldown_cmark::{Event, Tag};
    let mut quotes = Offsets::default();
    let mut links = Offsets::default();
    let normalized = blockquote::normalize(body, &mut quotes);
    let converted = links::convert(&normalized, &mut links, positions.is_some());
    let mut image_depth = 0usize;
    let mut code = false;
    let mut bounds = positions.as_ref().map(|_| Vec::new());
    let original = |byte| quotes.original(links.original(byte));
    let protected = footnotes::protect_math(&converted);
    let mut events = footnotes::events(&converted, &protected)
        .map(|(event, range, footnote)| {
            let Some(info) = positions.as_deref_mut() else {
                return (event, range);
            };
            let source = original(range.start)..original(range.end);
            match &event {
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::End(pulldown_cmark::TagEnd::CodeBlock) => code = false,
                Event::Start(Tag::TableCell) => info.cells.push(source.clone()),
                Event::Text(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::Code(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::Start(Tag::Image { .. })
                    if image_depth == 0 && !code =>
                {
                    if let Some(marker) = footnote {
                        info.footnotes.insert(info.spans.len(), marker);
                    }
                    info.spans.push(source.clone());
                }
                _ => {}
            }
            match &event {
                Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                    if image_depth == 0 {
                        let original = normalized
                            .get(links.original(range.start)..)
                            .unwrap_or_default();
                        info.targets.push((
                            dest_url.to_string(),
                            original.starts_with("[[") || original.starts_with("![["),
                        ));
                    }
                    if matches!(event, Event::Start(Tag::Image { .. })) {
                        image_depth = image_depth.saturating_add(1);
                    }
                }
                Event::End(pulldown_cmark::TagEnd::Image) => {
                    image_depth = image_depth.saturating_sub(1);
                }
                Event::Start(Tag::Item) => info.markers.push(None),
                Event::TaskListMarker(_) => {
                    let pos = quotes.original(links.original(range.start));
                    if let Some(slot) = info.markers.last_mut()
                        && body.get(pos..pos.saturating_add(3)) == converted.get(range)
                    {
                        *slot = Some(pos);
                    }
                }
                _ => {}
            }
            (event, source)
        })
        .peekable();
    let blocks = parse::parse_blocks(&mut events, None, &mut bounds);
    if let Some(info) = positions {
        info.blocks = bounds.unwrap_or_default();
    }
    blocks
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn parses_nested_document_structure() {
        let document = parse_markdown("# Title\n\n> 1. **bold** and [[Page|alias]]\n>    - child");

        assert!(
            matches!(
                document.blocks.as_slice(),
                [
                    MarkdownBlock::Heading { level: 1, .. },
                    MarkdownBlock::BlockQuote(blocks)
                ] if matches!(blocks.as_slice(), [MarkdownBlock::List { start: Some(1), items }]
                    if matches!(items[0].blocks.as_slice(), [MarkdownBlock::Paragraph(_), MarkdownBlock::List { start: None, .. }]))
            ),
            "{:#?}",
            document.blocks
        );
        let MarkdownBlock::BlockQuote(quoted) = &document.blocks[1] else {
            unreachable!()
        };
        let MarkdownBlock::List { items, .. } = &quoted[0] else {
            unreachable!()
        };
        assert_eq!(
            items[0].blocks[0],
            MarkdownBlock::Paragraph(vec![
                MarkdownInline::Strong(vec![MarkdownInline::Text("bold".into())]),
                MarkdownInline::Text(" and ".into()),
                MarkdownInline::Link {
                    url: "Page".into(),
                    content: vec![MarkdownInline::Text("alias".into())],
                },
            ])
        );
    }

    #[test]
    fn parses_task_list_markers() {
        let document = parse_markdown("- [ ] todo\n- [x] **done**\n- plain");
        let MarkdownBlock::List { items, .. } = &document.blocks[0] else {
            panic!("expected list, got {:#?}", document.blocks)
        };
        let tasks: Vec<_> = items.iter().map(|item| item.task).collect();
        assert_eq!(tasks, vec![Some(false), Some(true), None]);
        assert_eq!(
            items[0].blocks,
            vec![MarkdownBlock::Paragraph(vec![MarkdownInline::Text(
                "todo".into()
            )])]
        );
        assert_eq!(
            items[1].blocks,
            vec![MarkdownBlock::Paragraph(vec![MarkdownInline::Strong(
                vec![MarkdownInline::Text("done".into())]
            )])]
        );
        assert_eq!(items[2].task, None);
    }

    #[test]
    fn parses_tables() {
        let document = parse_markdown("| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |");
        let MarkdownBlock::Table { headers, rows } = &document.blocks[0] else {
            panic!("expected table, got {:#?}", document.blocks)
        };
        let plain = |cells: &[Vec<MarkdownInline>]| -> Vec<String> {
            cells
                .iter()
                .map(|cell| match cell.as_slice() {
                    [MarkdownInline::Text(text)] => text.clone(),
                    _ => format!("{cell:?}"),
                })
                .collect()
        };
        assert_eq!(plain(headers), ["A", "B"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(plain(&rows[0]), ["1", "2"]);
        assert_eq!(plain(&rows[1]), ["3", "4"]);
    }
}
