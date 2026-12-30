//! Lay out notes before recording positions. Moving the original events keeps
//! every child span, link, table cell and task marker tied to its source.
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Footnote {
    /// One-based, in order of first reference.
    pub number: u32,
    pub definition: bool,
}

type Token<'a> = (Event<'a>, Range<usize>);
type Positioned<'a> = (Event<'a>, Range<usize>, Option<Footnote>);

struct Definition<'a> {
    marker: Range<usize>,
    content: Vec<Token<'a>>,
}

#[derive(Default)]
struct Layout<'a> {
    output: Vec<Positioned<'a>>,
    numbers: HashMap<String, u32>,
    pending: VecDeque<(u32, Definition<'a>)>,
    next: u32,
}

// A definition can interrupt a paragraph before the inline parser sees
// the closing dollar signs. Mask only those openers inside real math spans,
// keeping byte offsets identical. The reader takes the literal from text.
pub(super) fn protect_math(text: &str) -> Cow<'_, str> {
    let mut protected = Cow::Borrowed(text);
    if text.contains('$') && text.contains("[^") && text.contains("]:") {
        let options = super::options().difference(Options::ENABLE_FOOTNOTES) | Options::ENABLE_MATH;
        for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
            if matches!(event, Event::DisplayMath(_) | Event::InlineMath(_))
                && let Some(formula) = text.get(range.clone())
                && formula.contains('\n')
                && formula.contains("[^")
            {
                protected
                    .to_mut()
                    .replace_range(range, &formula.replace("[^", "[ "));
            }
        }
    }
    protected
}

pub(super) fn events<'a>(
    text: &'a str,
    protected: &'a str,
) -> impl Iterator<Item = Positioned<'a>> {
    let candidate = text.contains("[^") || text.contains("^[");
    let mut options = super::options();
    options.set(Options::ENABLE_MATH, candidate);
    let mut input = Parser::new_ext(protected, options).into_offset_iter();
    // Ordinary notes retain the streaming parser without an event buffer.
    let notes = if candidate {
        arrange(text, &mut input)
    } else {
        Vec::new()
    };
    input
        .map(|(event, range)| (event, range, None))
        .chain(notes)
}

fn arrange<'a>(text: &'a str, input: &mut impl Iterator<Item = Token<'a>>) -> Vec<Positioned<'a>> {
    let mut body = Vec::new();
    let mut definitions = Vec::new();
    let mut named = HashMap::new();
    while let Some((event, range)) = input.next() {
        if let Event::Start(Tag::FootnoteDefinition(label)) = event {
            let content = input
                .by_ref()
                .take_while(|(e, _)| !matches!(e, Event::End(TagEnd::FootnoteDefinition)))
                .collect();
            let start = range.start;
            let end = text
                .get(range)
                .and_then(|s| s.find("]:"))
                .map_or(start, |n| start.saturating_add(n).saturating_add(2));
            named
                .entry(label.to_lowercase())
                .or_insert(definitions.len());
            definitions.push(Some(Definition {
                marker: start..end,
                content,
            }));
        } else {
            body.push((event, range));
        }
    }

    let mut layout = Layout::default();
    layout.render(text, body, &named, &mut definitions);
    while let Some((number, note)) = layout.pending.pop_front() {
        let marker = Some(Footnote {
            number,
            definition: true,
        });
        let content = layout.prefix(note, format!("{number}. "), marker);
        layout.render(text, content, &named, &mut definitions);
    }
    // Keep unreferenced and duplicate definitions readable, under their
    // authored label, without inventing a backlink to a nonexistent call.
    for note in definitions.into_iter().flatten() {
        let label = text.get(note.marker.clone()).unwrap_or_default();
        let content = layout.prefix(note, format!("{label} "), None);
        for (event, range) in content {
            layout.literal(text, event, range);
        }
    }
    layout.output
}

impl<'a> Layout<'a> {
    fn enqueue(&mut self, note: Definition<'a>) -> u32 {
        self.next = self.next.saturating_add(1);
        self.pending.push_back((self.next, note));
        self.next
    }

    fn reference(&mut self, number: u32, range: Range<usize>) {
        let digits = number
            .to_string()
            .chars()
            .filter_map(|digit| {
                "⁰¹²³⁴⁵⁶⁷⁸⁹"
                    .chars()
                    .nth(usize::try_from(digit.to_digit(10)?).ok()?)
            })
            .collect::<String>();
        self.output.push((
            Event::Text(digits.into()),
            range,
            Some(Footnote {
                number,
                definition: false,
            }),
        ));
    }

    fn prefix(
        &mut self,
        mut note: Definition<'a>,
        value: String,
        marker: Option<Footnote>,
    ) -> Vec<Token<'a>> {
        let paragraph = matches!(
            note.content.first(),
            Some((Event::Start(Tag::Paragraph), _))
        );
        let mut range = note.marker.clone();
        if paragraph {
            let (_, first) = note.content.remove(0);
            range.end = range.end.max(first.end);
        }
        self.output
            .push((Event::Start(Tag::Paragraph), range.clone(), None));
        self.output
            .push((Event::Text(value.into()), note.marker, marker));
        if !paragraph {
            self.output
                .push((Event::End(TagEnd::Paragraph), range, None));
        }
        note.content
    }

    fn literal(&mut self, text: &'a str, event: Event<'a>, range: Range<usize>) {
        let event = match event {
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) => {
                Event::Text(text.get(range.clone()).unwrap_or_default().into())
            }
            other => other,
        };
        self.output.push((event, range, None));
    }

    fn render(
        &mut self,
        text: &'a str,
        tokens: Vec<Token<'a>>,
        named: &HashMap<String, usize>,
        definitions: &mut [Option<Definition<'a>>],
    ) {
        let mut input = tokens.into_iter();
        while let Some((event, range)) = input.next() {
            if matches!(event, Event::Start(Tag::Image { .. })) {
                self.literal(text, event, range);
                for (event, range) in input.by_ref() {
                    let end = matches!(event, Event::End(TagEnd::Image));
                    self.literal(text, event, range);
                    if end {
                        break;
                    }
                }
                continue;
            }
            if let Event::FootnoteReference(label) = &event {
                let key = label.to_lowercase();
                let number = self.numbers.get(&key).copied().or_else(|| {
                    let note = definitions.get_mut(*named.get(&key)?)?.take()?;
                    let number = self.enqueue(note);
                    self.numbers.insert(key, number);
                    Some(number)
                });
                if let Some(number) = number {
                    self.reference(number, range);
                    continue;
                }
            }
            if let Event::Text(value) = &event
                && let Some(prefix) = value.strip_suffix('^')
                && let Some(start) = range.end.checked_sub(1)
                && text.get(start..).is_some_and(|s| s.starts_with("^["))
                && !escaped(text, start)
                && let Some((count, end)) = inline_end(input.as_slice())
            {
                if !prefix.is_empty() {
                    self.literal(
                        text,
                        Event::Text(prefix.to_owned().into()),
                        range.start..start,
                    );
                }
                let mut content = vec![(Event::Start(Tag::Paragraph), start..end)];
                content.extend(input.by_ref().skip(1).take(count));
                content.push((Event::End(TagEnd::Paragraph), start..end));
                input.next();
                let number = self.enqueue(Definition {
                    marker: start..range.end.saturating_add(1),
                    content,
                });
                self.reference(number, start..end);
                continue;
            }
            self.literal(text, event, range);
        }
    }
}

fn escaped(text: &str, start: usize) -> bool {
    text.get(..start)
        .unwrap_or_default()
        .bytes()
        .rev()
        .take_while(|b| *b == b'\\')
        .count()
        % 2
        == 1
}

// Pulldown emits unmatched brackets as individual text events. Move a
// balanced inline run only, never the end of its containing paragraph.
fn inline_end(tokens: &[Token<'_>]) -> Option<(usize, usize)> {
    let ((Event::Text(open), _), rest) = tokens.split_first()? else {
        return None;
    };
    if open.as_ref() != "[" {
        return None;
    }
    let mut depth = 0usize;
    for (count, (event, range)) in rest.iter().enumerate() {
        match event {
            Event::Text(s) if s.as_ref() == "]" => {
                return (depth == 0 && count > 0).then_some((count, range.end));
            }
            Event::Text(s) if s.as_ref() == "[" => return None,
            Event::Start(_) => depth = depth.checked_add(1)?,
            Event::End(_) => depth = depth.checked_sub(1)?,
            Event::SoftBreak | Event::HardBreak => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
