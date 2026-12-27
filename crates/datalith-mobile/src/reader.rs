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
    pub path: Option<String>,
    pub image: Option<String>,
}

#[derive(Default, uniffi::Record)]
pub struct Paragraph {
    pub heading: u32,
    pub prefix: String,
    pub runs: Vec<Run>,
    pub list_depth: u32,
    pub task: Option<bool>,
    pub quote_depth: u32,
    pub rule: bool,
    /// Header first, then body rows. Cells retain their inline formatting.
    pub table: Vec<Vec<Vec<Run>>>,
    pub code: bool,
}

#[derive(uniffi::Record)]
pub struct Property {
    pub name: String,
    pub items: Vec<Run>,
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
                items: Vec::new(),
            });
        }
        for prop in front.properties {
            let items: Vec<_> = prop.values.into_iter().map(property_item).collect();
            let value = items
                .iter()
                .map(|item| item.value.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            properties.push(Property {
                items,
                name: prop.key,
                value,
            });
        }
    }
    let mut paragraphs = Vec::new();
    blocks(doc.blocks, 0, 0, &mut paragraphs);
    Reading {
        properties,
        paragraphs,
    }
}

fn property_item(item: FrontmatterValue) -> Run {
    let (value, link) = match item {
        FrontmatterValue::Text(s) => (s, None),
        FrontmatterValue::Boolean(b) => (b.to_string(), None),
        FrontmatterValue::Link { label, target } => (label, Some(target)),
    };
    Run {
        value,
        link,
        ..Run::default()
    }
}

/// Resolve all destinations against the same snapshot of the open folder.
#[uniffi::export]
#[must_use]
pub fn read_note_in_folder(source: &str, current: &str, files: &[String]) -> Reading {
    let mut reading = read_note(source);
    let paths = crate::files::LinkPaths::new(files.iter().map(String::as_str));
    let properties = reading.properties.iter_mut().flat_map(|p| &mut p.items);
    let body = reading.paragraphs.iter_mut().flat_map(|p| {
        p.runs
            .iter_mut()
            .chain(p.table.iter_mut().flatten().flatten())
    });
    for run in properties.chain(body) {
        if let Some(target) = run.image.as_ref().or(run.link.as_ref()) {
            run.path = paths.resolve(current, target);
        }
    }
    reading
}

fn marker(start: Option<u64>, index: usize) -> String {
    start.map_or_else(
        || "• ".to_owned(),
        |n| {
            format!(
                "{}. ",
                n.saturating_add(u64::try_from(index).unwrap_or_default())
            )
        },
    )
}

fn blocks(items: Vec<Block>, list_depth: u32, quote_depth: u32, out: &mut Vec<Paragraph>) {
    for item in items {
        let mut p = Paragraph {
            list_depth,
            quote_depth,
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
            Block::Rule => p.rule = true,
            Block::BlockQuote(children) => {
                blocks(children, list_depth, quote_depth.saturating_add(1), out);
                continue;
            }
            Block::List { start, items } => {
                for (i, child) in items.into_iter().enumerate() {
                    let first = out.len();
                    blocks(child.blocks, list_depth.saturating_add(1), quote_depth, out);
                    if let Some(line) = out.get_mut(first) {
                        line.task = child.task;
                        if child.task.is_none() {
                            line.prefix = marker(start, i);
                        }
                    }
                }
                continue;
            }
            Block::Table { headers, rows } => {
                for row in std::iter::once(headers).chain(rows) {
                    let mut cells = Vec::new();
                    for cell in row {
                        let mut content = Vec::new();
                        runs(cell, &Run::default(), &mut content);
                        cells.push(content);
                    }
                    p.table.push(cells);
                }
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
                run.image = Some(url);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_links_and_structure_in_a_folder_note() {
        let source = "---\ntags: [sun, soil]\n---\n> - [x] [[Garden]]\n\n| Photo | Next |\n|---|---|\n| ![Plant](plant.png) | [[Winter]] |";
        let note = read_note_in_folder(source, "May.md", &["Garden.md".into(), "plant.png".into()]);
        assert_eq!(note.properties.first().map(|p| p.items.len()), Some(2));
        let task = note.paragraphs.first();
        assert_eq!(task.and_then(|p| p.task), Some(true));
        assert_eq!(task.map(|p| p.quote_depth), Some(1));
        assert_eq!(
            task.and_then(|p| p.runs.first()?.path.as_deref()),
            Some("Garden.md")
        );
        let row = note.paragraphs.last().and_then(|p| p.table.get(1));
        assert!(
            row.and_then(|r| r.first()?.first())
                .is_some_and(|run| run.image.is_some() && run.path.as_deref() == Some("plant.png"))
        );
        assert!(
            row.and_then(|r| r.last()?.first())
                .is_some_and(|run| run.link.is_some() && run.path.is_none())
        );
    }
}
