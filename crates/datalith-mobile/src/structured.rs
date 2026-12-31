//! Preorder blocks avoid recursive foreign records and keep list and quote boundaries.
use crate::{IndexState, MobileCatalog, VaultError, storage::validate};
use datalith_core::file_types::FileKind;
use datalith_core::markdown::{
    self, FrontmatterValue, MarkdownBlock as Block, MarkdownInline as Inline, PropertyValue,
};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Destination {
    Local { path: String },
    External { url: String },
    Missing { target: String },
    Loading { target: String },
    Failed { target: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum InlineStyle {
    Strong,
    Emphasis,
    Code,
}

/// References and the corresponding definition share a document-local number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Footnote {
    pub number: u32,
    pub definition: bool,
}

#[derive(Clone, Default, Debug, uniffi::Record)]
pub struct NoteSpan {
    pub source_start: u32,
    pub source_end: u32,
    pub value: String,
    pub styles: Vec<InlineStyle>,
    /// Authored destination, including a heading that the resolved file path omits.
    pub target: Option<String>,
    pub link: Option<Destination>,
    pub media: Option<Destination>,
    pub embed: bool,
    pub wiki: bool,
    pub footnote: Option<Footnote>,
}

#[derive(Debug, uniffi::Enum)]
pub enum NoteValue {
    Text {
        value: String,
    },
    Numeric {
        value: String,
    },
    Flag {
        value: bool,
    },
    Link {
        label: String,
        destination: Destination,
    },
}

#[derive(Debug, uniffi::Record)]
pub struct NoteProperty {
    pub name: String,
    pub list: bool,
    pub values: Vec<NoteValue>,
}

#[derive(Clone, Copy, Debug, Default, uniffi::Record)]
pub struct Checkbox {
    pub source_start: u32,
    pub source_end: u32,
    pub offset: u32,
    pub checked: bool,
}

#[derive(Debug, uniffi::Enum)]
pub enum BlockContent {
    Heading {
        level: u32,
        spans: Vec<NoteSpan>,
    },
    Paragraph {
        spans: Vec<NoteSpan>,
    },
    Items {
        start: Option<u64>,
    },
    Item {
        checkbox: Option<Checkbox>,
    },
    Quote {
        callout: Option<String>,
    },
    Table {
        headers: Vec<Vec<NoteSpan>>,
        rows: Vec<Vec<Vec<NoteSpan>>>,
    },
    Code {
        language: Option<String>,
        value: String,
    },
    Rule,
}

/// Half-open UTF-16 offsets in the original, unmodified note.
#[derive(Debug, Default, uniffi::Record)]
pub struct SourceRange {
    pub start: u32,
    pub end: u32,
}

pub type ReaderList = markdown::ListLayout<Checkbox>;

#[uniffi::remote(Record)]
pub struct ReaderList {
    pub depth: u32,
    pub prefix: String,
    pub checkbox: Option<Checkbox>,
}

#[derive(Debug, uniffi::Record)]
pub struct NoteBlock {
    pub source_start: u32,
    pub source_end: u32,
    pub depth: u32,
    pub content: BlockContent,
    pub list: ReaderList,
    /// Header cells first, then body rows from left to right, including empty cells.
    pub table_cells: Vec<SourceRange>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NoteHeading {
    pub level: u32,
    pub text: String,
    pub position: u32,
}

#[uniffi::export]
#[must_use]
pub fn heading_anchor(titles: &[String], anchor: &str) -> Option<u32> {
    u32::try_from(markdown::heading_anchor(titles, anchor)?).ok()
}

/// Index in the ordered reader outline, or None before its first heading.
#[uniffi::export]
#[must_use]
pub fn current_heading(headings: &[NoteHeading], position: u32) -> Option<u32> {
    let next = headings.partition_point(|heading| heading.position <= position);
    u32::try_from(next.checked_sub(1)?).ok()
}

#[derive(Debug, uniffi::Record)]
pub struct ReaderModel {
    pub headings: Vec<NoteHeading>,
    pub properties: Vec<NoteProperty>,
    pub property_error: Option<String>,
    pub blocks: Vec<NoteBlock>,
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn reader(&self, current: &str, source: &str) -> ReaderModel {
        let doc = markdown::positioned_note(source);
        // Block and child spans overlap, so a single forward cursor would
        // repeatedly rescan long parents. Translate all byte boundaries once.
        let mut offsets = Vec::with_capacity(source.len().saturating_add(1));
        let mut units = 0u32;
        for ch in source.chars() {
            offsets.extend(std::iter::repeat_n(units, ch.len_utf8()));
            units = units.saturating_add(u32::try_from(ch.len_utf16()).unwrap_or_default());
        }
        offsets.push(units);
        let ranges = |ranges: Vec<std::ops::Range<usize>>| {
            ranges
                .into_iter()
                .map(|range| {
                    let start = offsets.get(range.start).copied().unwrap_or(units);
                    let end = offsets.get(range.end).copied().unwrap_or(units);
                    SourceRange {
                        start,
                        end: end.max(start),
                    }
                })
                .collect::<Vec<_>>()
                .into_iter()
        };
        let mut builder = Builder {
            targets: self.destinations(current, &doc),
            block_ranges: ranges(doc.positions.blocks),
            span_ranges: ranges(doc.positions.spans).enumerate(),
            footnotes: doc.positions.footnotes,
            cells: ranges(doc.positions.cells),
            source,
            syntax: doc.positions.targets.into_iter(),
            markers: doc.positions.markers.into_iter(),
            offsets: &offsets,
            blocks: Vec::new(),
        };
        let properties = doc
            .properties
            .into_iter()
            .map(|property| NoteProperty {
                name: property.key,
                list: property.list,
                values: property
                    .values
                    .into_iter()
                    .map(|v| builder.property(v))
                    .collect(),
            })
            .collect();
        builder.blocks(doc.blocks, 0, &mut ReaderList::default());
        let headings = builder
            .blocks
            .iter()
            .filter_map(|block| {
                let BlockContent::Heading { level, spans } = &block.content else {
                    return None;
                };
                let text = spans
                    .iter()
                    .map(|s| s.value.as_str())
                    .collect::<String>()
                    .replace('\n', " ");
                Some(NoteHeading {
                    level: *level,
                    text,
                    position: block.source_start,
                })
            })
            .collect();
        ReaderModel {
            headings,
            properties,
            property_error: doc.error,
            blocks: builder.blocks,
        }
    }

    /// # Errors
    /// Only known image formats inside the granted or embedded vault can be read.
    pub fn image_bytes(&self, path: String) -> Result<Vec<u8>, VaultError> {
        validate(&path)?;
        if FileKind::for_path(Path::new(&path)) != Some(FileKind::Image) {
            return Err(VaultError::Unavailable);
        }
        if let Some(session) = &self.session {
            session.provider.read(path)
        } else {
            datalith_vault::source::embedded_bytes(&self.index.root().join(path))
                .map(<[u8]>::to_vec)
                .ok_or(VaultError::Unavailable)
        }
    }
}

struct Builder<'a> {
    block_ranges: std::vec::IntoIter<SourceRange>,
    span_ranges: std::iter::Enumerate<std::vec::IntoIter<SourceRange>>,
    footnotes: HashMap<usize, markdown::Footnote>,
    cells: std::vec::IntoIter<SourceRange>,
    source: &'a str,
    syntax: std::vec::IntoIter<(String, bool)>,
    markers: std::vec::IntoIter<Option<usize>>,
    offsets: &'a [u32],
    blocks: Vec<NoteBlock>,
    targets: HashMap<String, Destination>,
}

impl MobileCatalog {
    fn destinations(
        &self,
        current: &str,
        doc: &markdown::PositionedNote,
    ) -> HashMap<String, Destination> {
        let properties = doc
            .properties
            .iter()
            .flat_map(|p| &p.values)
            .filter_map(|v| match v {
                PropertyValue::Scalar(FrontmatterValue::Link { target, .. }) => Some(target),
                _ => None,
            });
        let state = match self.state() {
            IndexState::Loading if !self.awaiting_listing() => IndexState::Ready,
            state => state,
        };
        let paths = std::cell::OnceCell::new();
        properties
            .chain(doc.positions.targets.iter().map(|(s, _)| s))
            .filter(|target| !markdown::is_external_url(target))
            .map(|target| {
                let target = target.clone();
                if target.starts_with('#') {
                    return (
                        target,
                        Destination::Local {
                            path: current.to_owned(),
                        },
                    );
                }
                let path = (state == IndexState::Ready)
                    .then(|| {
                        paths
                            .get_or_init(|| self.link_paths())
                            .resolve(current, &target)
                    })
                    .flatten();
                let result = match state {
                    IndexState::Loading => Destination::Loading {
                        target: target.clone(),
                    },
                    IndexState::Error => Destination::Failed {
                        target: target.clone(),
                    },
                    _ => path.map_or_else(
                        || Destination::Missing {
                            target: target.clone(),
                        },
                        |path| Destination::Local { path },
                    ),
                };
                (target, result)
            })
            .collect()
    }
}

impl Builder<'_> {
    fn destination(&self, target: String) -> Destination {
        if markdown::is_external_url(&target) {
            return Destination::External { url: target };
        }
        self.targets
            .get(&target)
            .cloned()
            .unwrap_or(Destination::Missing { target })
    }

    fn property(&self, v: PropertyValue) -> NoteValue {
        match v {
            PropertyValue::Number(value) => NoteValue::Numeric { value },
            PropertyValue::Scalar(FrontmatterValue::Text(value)) => NoteValue::Text { value },
            PropertyValue::Scalar(FrontmatterValue::Boolean(value)) => NoteValue::Flag { value },
            PropertyValue::Scalar(FrontmatterValue::Link { label, target }) => NoteValue::Link {
                label,
                destination: self.destination(target),
            },
        }
    }

    fn checkbox(&mut self) -> Option<Checkbox> {
        let byte = self.markers.next()??;
        let offset = *self.offsets.get(byte)?;
        let checked = match self.source.get(byte..byte.checked_add(3)?)? {
            "[x]" | "[X]" => true,
            "[ ]" => false,
            _ => return None,
        };
        Some(Checkbox {
            offset,
            source_start: offset,
            source_end: offset.checked_add(3)?,
            checked,
        })
    }

    fn blocks(&mut self, blocks: Vec<Block>, depth: u32, list: &mut ReaderList) {
        for block in blocks {
            let range = self.block_ranges.next().unwrap_or_default();
            let mut table_cells = Vec::new();
            let deeper = depth.saturating_add(1);
            let content = match block {
                Block::Heading { level, content } => BlockContent::Heading {
                    level,
                    spans: self.spans(content),
                },
                Block::Paragraph(content) => BlockContent::Paragraph {
                    spans: self.spans(content),
                },
                Block::Rule => BlockContent::Rule,
                Block::Code { language, content } => BlockContent::Code {
                    language,
                    value: content,
                },
                Block::Table { headers, rows } => {
                    let count = rows
                        .iter()
                        .fold(headers.len(), |count, row| count.saturating_add(row.len()));
                    table_cells.extend(self.cells.by_ref().take(count));
                    BlockContent::Table {
                        headers: headers.into_iter().map(|c| self.spans(c)).collect(),
                        rows: rows
                            .into_iter()
                            .map(|row| row.into_iter().map(|c| self.spans(c)).collect())
                            .collect(),
                    }
                }
                Block::List { start, items } => {
                    self.blocks.push(NoteBlock {
                        source_start: range.start,
                        source_end: range.end,
                        table_cells,
                        depth,
                        list: ReaderList::default(),
                        content: BlockContent::Items { start },
                    });
                    for (index, item) in items.into_iter().enumerate() {
                        let range = self.block_ranges.next().unwrap_or_default();
                        let checkbox = self.checkbox();
                        self.blocks.push(NoteBlock {
                            source_start: range.start,
                            source_end: range.end,
                            table_cells: Vec::new(),
                            depth: deeper,
                            list: ReaderList::default(),
                            content: BlockContent::Item { checkbox },
                        });
                        self.blocks(
                            item.blocks,
                            deeper.saturating_add(1),
                            &mut list.item(start, index, checkbox),
                        );
                    }
                    continue;
                }
                Block::BlockQuote(children) => {
                    let callout = callout(&children);
                    self.blocks.push(NoteBlock {
                        source_start: range.start,
                        source_end: range.end,
                        table_cells,
                        depth,
                        list: ReaderList::default(),
                        content: BlockContent::Quote { callout },
                    });
                    self.blocks(children, deeper, list);
                    continue;
                }
            };
            self.blocks.push(NoteBlock {
                source_start: range.start,
                source_end: range.end,
                table_cells,
                depth,
                list: list.row(),
                content,
            });
        }
    }

    fn spans(&mut self, items: Vec<Inline>) -> Vec<NoteSpan> {
        let mut spans = Vec::new();
        self.append(items, &NoteSpan::default(), &mut spans);
        spans
    }

    fn append(&mut self, items: Vec<Inline>, style: &NoteSpan, out: &mut Vec<NoteSpan>) {
        for item in items {
            let mut span = style.clone();
            match item {
                Inline::Text(value) => span.value = value,
                Inline::Break => span.value.push('\n'),
                Inline::Code(value) => {
                    span.styles.push(InlineStyle::Code);
                    span.value = value;
                }
                Inline::Image { url, alt } => {
                    span.value = alt;
                    span.embed = self
                        .syntax
                        .next()
                        .is_some_and(|(target, wiki)| wiki && target == url);
                    span.target = Some(url.clone());
                    span.media = Some(self.destination(url));
                }
                Inline::Strong(children) => {
                    span.styles.push(InlineStyle::Strong);
                    self.append(children, &span, out);
                    continue;
                }
                Inline::Emphasis(children) => {
                    span.styles.push(InlineStyle::Emphasis);
                    self.append(children, &span, out);
                    continue;
                }
                Inline::Link { url, content } => {
                    span.wiki = self
                        .syntax
                        .next()
                        .is_some_and(|(target, wiki)| wiki && target == url);
                    span.target = Some(url.clone());
                    span.link = Some(self.destination(url));
                    self.append(content, &span, out);
                    continue;
                }
            }
            if let Some((index, range)) = self.span_ranges.next() {
                span.source_start = range.start;
                span.source_end = range.end;
                span.footnote = self.footnotes.get(&index).map(|marker| Footnote {
                    number: marker.number,
                    definition: marker.definition,
                });
            }
            out.push(span);
        }
    }
}

fn callout(children: &[Block]) -> Option<String> {
    let Block::Paragraph(items) = children.first()? else {
        return None;
    };
    let text: String = items
        .iter()
        .map_while(|i| {
            if let Inline::Text(s) = i {
                Some(s.as_str())
            } else {
                None
            }
        })
        .collect();
    let (name, _) = text.strip_prefix("[!")?.split_once(']')?;
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| name.to_owned())
}

/// Revalidate against parser events, so literal examples in code cannot be edited.
#[uniffi::export]
#[must_use]
pub fn toggle_checkbox(source: String, offset: u32) -> Option<String> {
    let byte = crate::editing::byte_at(&source, offset)?;
    markdown::editing::toggle_checkbox(source, byte)
}
