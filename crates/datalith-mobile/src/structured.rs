//! Preorder blocks avoid recursive foreign records and keep list and quote boundaries.
use crate::{IndexState, MobileCatalog, VaultError, files::link_names, storage::validate};
use datalith_core::file_types::FileKind;
use datalith_core::markdown::{
    self, FrontmatterValue, MarkdownBlock as Block, MarkdownInline as Inline, PropertyValue,
};
use std::collections::{BTreeSet, HashMap};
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

#[derive(Clone, Default, Debug, uniffi::Record)]
pub struct NoteSpan {
    pub value: String,
    pub styles: Vec<InlineStyle>,
    pub link: Option<Destination>,
    pub media: Option<Destination>,
    pub embed: bool,
    pub wiki: bool,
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

#[derive(Debug, uniffi::Record)]
pub struct Checkbox {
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

#[derive(Debug, uniffi::Record)]
pub struct NoteBlock {
    pub depth: u32,
    pub content: BlockContent,
}

#[derive(Debug, uniffi::Record)]
pub struct ReaderModel {
    pub properties: Vec<NoteProperty>,
    pub property_error: Option<String>,
    pub blocks: Vec<NoteBlock>,
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn reader(&self, current: &str, source: &str) -> ReaderModel {
        let doc = markdown::positioned_note(source);
        let mut builder = Builder {
            source,
            targets: self.destinations(current, &doc),
            syntax: doc.positions.targets.into_iter(),
            markers: doc.positions.markers.into_iter(),
            byte: 0,
            units: 0,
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
        builder.blocks(doc.blocks, 0);
        ReaderModel {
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
            session.provider()?.read(path)
        } else {
            datalith_vault::source::embedded_bytes(&self.index.root().join(path))
                .map(<[u8]>::to_vec)
                .ok_or(VaultError::Unavailable)
        }
    }
}

struct Builder<'a> {
    source: &'a str,
    syntax: std::vec::IntoIter<(String, bool)>,
    markers: std::vec::IntoIter<Option<usize>>,
    byte: usize,
    units: u32,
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
        let mut queries = BTreeSet::new();
        let mut names = HashMap::new();
        for target in properties.chain(doc.positions.targets.iter().map(|(s, _)| s)) {
            if !markdown::is_external_url(target)
                && let Some((local, fallback)) = link_names(current, target)
            {
                queries.insert(local.clone());
                queries.extend(fallback.iter().cloned());
                names.insert(target.clone(), (local, fallback));
            }
        }
        let state = self.state();
        let root = self.index.root();
        let paths = if state == IndexState::Ready && !queries.is_empty() {
            self.index.resolve_paths(queries)
        } else {
            std::collections::BTreeMap::new()
        };
        let resolve = |key: &str| paths.get(key)?.as_ref()?.strip_prefix(&root).ok()?.to_str();
        names
            .into_iter()
            .map(|(target, (local, fallback))| {
                let path = resolve(&local)
                    .filter(|path| {
                        datalith_core::links::qualified_target(path).eq_ignore_ascii_case(&local)
                    })
                    .or_else(|| resolve(fallback.as_deref()?));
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
                        |p| Destination::Local { path: p.to_owned() },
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
        let delta = self.source.get(self.byte..byte)?.encode_utf16().count();
        self.units = self.units.checked_add(u32::try_from(delta).ok()?)?;
        self.byte = byte;
        let checked = match self.source.get(byte..byte.checked_add(3)?)? {
            "[x]" | "[X]" => true,
            "[ ]" => false,
            _ => return None,
        };
        Some(Checkbox {
            offset: self.units,
            checked,
        })
    }

    fn blocks(&mut self, blocks: Vec<Block>, depth: u32) {
        for block in blocks {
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
                Block::Table { headers, rows } => BlockContent::Table {
                    headers: headers.into_iter().map(|c| self.spans(c)).collect(),
                    rows: rows
                        .into_iter()
                        .map(|row| row.into_iter().map(|c| self.spans(c)).collect())
                        .collect(),
                },
                Block::List { start, items } => {
                    self.blocks.push(NoteBlock {
                        depth,
                        content: BlockContent::Items { start },
                    });
                    for item in items {
                        let checkbox = self.checkbox();
                        self.blocks.push(NoteBlock {
                            depth: deeper,
                            content: BlockContent::Item { checkbox },
                        });
                        self.blocks(item.blocks, deeper.saturating_add(1));
                    }
                    continue;
                }
                Block::BlockQuote(children) => {
                    let callout = callout(&children);
                    self.blocks.push(NoteBlock {
                        depth,
                        content: BlockContent::Quote { callout },
                    });
                    self.blocks(children, deeper);
                    continue;
                }
            };
            self.blocks.push(NoteBlock { depth, content });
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
                    span.link = Some(self.destination(url));
                    self.append(content, &span, out);
                    continue;
                }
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
pub fn toggle_checkbox(mut source: String, offset: u32) -> Option<String> {
    let mut byte = 0usize;
    let mut units = 0u32;
    for marker in markdown::positioned_note(&source)
        .positions
        .markers
        .into_iter()
        .flatten()
    {
        let count = u32::try_from(source.get(byte..marker)?.encode_utf16().count()).ok()?;
        byte = marker;
        units = units.checked_add(count)?;
        if units == offset {
            let pos = marker.checked_add(1)?;
            let replacement = match source.as_bytes().get(pos)? {
                b'x' | b'X' => " ",
                b' ' => "x",
                _ => return None,
            };
            source.replace_range(pos..pos.checked_add(1)?, replacement);
            return Some(source);
        }
    }
    None
}
