//! Nonrecursive runs for native attributed text, from the same document tree as the desktop.
use datalith_core::markdown::{
    FrontmatterValue, MarkdownBlock as Block, MarkdownInline as Inline, parse_markdown,
};

#[derive(Default, Clone, uniffi::Record)]
pub struct Run {
    pub value: String,
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Default, uniffi::Record)]
pub struct Paragraph {
    pub heading: u32,
    pub prefix: String,
    pub runs: Vec<Run>,
    pub code: bool,
}

#[derive(uniffi::Record)]
pub struct Property {
    pub name: String,
    pub value: String,
}

#[derive(uniffi::Record)]
pub struct Reading {
    pub properties: Vec<Property>,
    pub paragraphs: Vec<Paragraph>,
}

/// Parse a note without sending markup to the native text renderers.
#[uniffi::export]
#[must_use]
pub fn read_note(source: &str) -> Reading {
    let doc = parse_markdown(source);
    let mut properties = Vec::new();
    if let Some(front) = doc.frontmatter {
        if let Some(error) = front.error {
            properties.push(Property {
                name: String::new(),
                value: error,
            });
        }
        for prop in front.properties {
            let value = prop
                .values
                .into_iter()
                .map(|v| match v {
                    FrontmatterValue::Text(s) | FrontmatterValue::Link { label: s, .. } => s,
                    FrontmatterValue::Boolean(b) => b.to_string(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            properties.push(Property {
                name: prop.key,
                value,
            });
        }
    }
    let mut paragraphs = Vec::new();
    blocks(doc.blocks, "", &mut paragraphs);
    Reading {
        properties,
        paragraphs,
    }
}

fn blocks(items: Vec<Block>, prefix: &str, out: &mut Vec<Paragraph>) {
    for item in items {
        let mut p = Paragraph {
            prefix: prefix.to_owned(),
            ..Paragraph::default()
        };
        match item {
            Block::Heading { level, content } => {
                p.heading = level;
                runs(content, &Run::default(), &mut p.runs);
            }
            Block::Paragraph(content) => runs(content, &Run::default(), &mut p.runs),
            Block::Code { content, .. } => {
                p.code = true;
                p.runs.push(Run {
                    value: content,
                    code: true,
                    ..Run::default()
                });
            }
            Block::Rule => "────────".clone_into(&mut p.prefix),
            Block::BlockQuote(children) => {
                blocks(children, &format!("{prefix}│ "), out);
                continue;
            }
            Block::List { start, items } => {
                for (i, child) in items.into_iter().enumerate() {
                    let marker = match child.task {
                        Some(true) => "☑ ".to_owned(),
                        Some(false) => "☐ ".to_owned(),
                        None => start.map_or_else(
                            || "• ".to_owned(),
                            |s| {
                                format!(
                                    "{}. ",
                                    s.saturating_add(u64::try_from(i).unwrap_or_default())
                                )
                            },
                        ),
                    };
                    blocks(child.blocks, &format!("{prefix}{marker}"), out);
                }
                continue;
            }
            Block::Table { headers, rows } => {
                for (i, row) in std::iter::once(headers).chain(rows).enumerate() {
                    let mut line = Paragraph::default();
                    for cell in row {
                        if !line.runs.is_empty() {
                            line.runs.push(Run {
                                value: "  │  ".to_owned(),
                                ..Run::default()
                            });
                        }
                        runs(
                            cell,
                            &Run {
                                strong: i == 0,
                                ..Run::default()
                            },
                            &mut line.runs,
                        );
                    }
                    out.push(line);
                }
                continue;
            }
        }
        out.push(p);
    }
}

fn runs(items: Vec<Inline>, style: &Run, out: &mut Vec<Run>) {
    for item in items {
        let mut run = style.clone();
        let children = match item {
            Inline::Text(s) => {
                run.value = s;
                None
            }
            Inline::Break => {
                run.value.push('\n');
                None
            }
            Inline::Code(s) => {
                run.value = s;
                run.code = true;
                None
            }
            Inline::Image { url, alt } => {
                run.link = Some(url);
                run.value = alt;
                None
            }
            Inline::Strong(c) => {
                run.strong = true;
                Some(c)
            }
            Inline::Emphasis(c) => {
                run.emphasis = true;
                Some(c)
            }
            Inline::Link { url, content } => {
                run.link = Some(url);
                Some(content)
            }
        };
        if let Some(children) = children {
            runs(children, &run, out);
        } else {
            out.push(run);
        }
    }
}
