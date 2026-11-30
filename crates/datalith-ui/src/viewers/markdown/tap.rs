//! Editing where the reader taps, on a touch screen.
//!
//! A tap on a note being read edits it with the cursor on the character
//! under the finger, the tapped line kept where it was. The rendered text of
//! a block differs from its source by its markup, so the character is found
//! in the source by walking both texts together.
//!
//! Task boxes and property switches keep their own tap: they stop it before
//! it reaches the page. So do links, but a link only answers a press it saw
//! go down in an earlier frame, which a quick tap can beat: the page opens
//! the link itself then.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{App, Entity, Pixels, Point, ScrollHandle, SharedString, TextLayout};

use crate::handler::{FileHandler, FileHandlerEvent};
use datalith_core::markdown::source;

/// A run of flowing text as laid out, so a tap finds the character under it.
pub(super) struct TapRun {
    /// The top-level block the run belongs to.
    pub block: usize,
    pub layout: TextLayout,
    pub text: SharedString,
    /// The ranges of `text` that open a link, and where each leads.
    pub links: Vec<(Range<usize>, String)>,
}

/// What a tap on a note being read needs: the runs laid out in this frame,
/// the source they come from and where the note's view sits.
#[derive(Clone)]
pub(super) struct Tapper {
    pub handler: Entity<FileHandler>,
    pub runs: Rc<RefCell<Vec<TapRun>>>,
    pub content: SharedString,
    pub starts: Rc<Vec<usize>>,
    pub scroll: ScrollHandle,
    /// How many children of the page come before the first block.
    pub first_block: usize,
}

/// What was tapped.
#[derive(Clone, Copy)]
pub(super) enum Target {
    /// The properties at the top of the note.
    Properties,
    /// A top-level block, by index.
    Block(usize),
    /// The page below the last block, or an empty note.
    End,
}

/// What a tap fell on.
enum Hit {
    /// Text, at this byte offset of the source.
    Text(usize),
    /// A link, to this target.
    Link(String),
}

/// The farthest a rendered character is looked for ahead in the source:
/// markup between two characters is short, a link's target the longest.
const LOOKAHEAD: usize = 96;

/// The byte offset in `source` after the characters of `rendered`, which
/// `source` shows once its markup is dropped. A character missing from the
/// source, like a list's number, is skipped; any white space matches any
/// other, as a line break in a paragraph reads as a space.
pub(super) fn source_offset(source: &str, rendered: &str) -> usize {
    let mut at = 0usize;
    for c in rendered.chars() {
        let Some(rest) = source.get(at..) else {
            break;
        };
        let found = rest
            .char_indices()
            .take(LOOKAHEAD)
            .find(|&(_, s)| s == c || (s.is_whitespace() && c.is_whitespace()));
        if let Some((index, s)) = found {
            at = at.saturating_add(index).saturating_add(s.len_utf8());
        }
    }
    at
}

impl Tapper {
    /// Answers a tap at `position` on the page: asks to edit there, unless
    /// it fell on a link, which opens itself. The tap goes no further.
    pub fn tap(&self, position: Point<Pixels>, cx: &mut App) {
        self.tap_on(self.target(position), position, cx);
    }

    /// Answers a tap on `target`.
    pub fn tap_on(&self, target: Target, position: Point<Pixels>, cx: &mut App) {
        cx.stop_propagation();
        let offset = match self.hit(target, position) {
            Hit::Text(offset) => offset,
            Hit::Link(url) => {
                self.handler.update(cx, |_, cx| {
                    cx.emit(FileHandlerEvent::LinkClicked(url, false));
                });
                return;
            }
        };
        let bounds = self.scroll.bounds();
        // A line low on the screen would sit under the keyboard about to
        // rise: it moves up to stay in view.
        let top = (f32::from(position.y) - f32::from(bounds.top()))
            .max(0.)
            .min(f32::from(bounds.size.height) * 0.4);
        let top = gpui_kit::px(top);
        self.handler.update(cx, |_, cx| {
            cx.emit(FileHandlerEvent::EditRequested { offset, top });
        });
    }

    /// The child of the page at the height of `position`: a tap in the
    /// gutter beside a line counts for its block, and one below the last
    /// block for the end of the note.
    fn target(&self, position: Point<Pixels>) -> Target {
        // The children are measured where they lie before the page scrolls.
        let y = gpui_kit::px(f32::from(position.y) - f32::from(self.scroll.offset().y));
        let mut child = None;
        let mut index = 0usize;
        while let Some(bounds) = self.scroll.bounds_for_item(index) {
            if bounds.top() > y {
                break;
            }
            child = Some((index, bounds));
            index = index.saturating_add(1);
        }
        match child {
            Some((last, bounds))
                if y > bounds.bottom()
                    && self
                        .scroll
                        .bounds_for_item(last.saturating_add(1))
                        .is_none() =>
            {
                Target::End
            }
            Some((index, _)) => index
                .checked_sub(self.first_block)
                .map_or(Target::Properties, Target::Block),
            None if self.first_block > 0 => Target::Properties,
            None => Target::Block(0),
        }
    }

    /// What lies under `position`.
    fn hit(&self, target: Target, position: Point<Pixels>) -> Hit {
        let content = self.content.as_ref();
        let block = match target {
            Target::End => return Hit::Text(content.trim_end().len()),
            // The first property: the line after the opening `---`.
            Target::Properties => {
                return Hit::Text(content.find('\n').map_or(0, |line| line.saturating_add(1)));
            }
            Target::Block(block) => block,
        };
        let start = self.starts.get(block).copied().unwrap_or(content.len());
        let end = self
            .starts
            .get(block.saturating_add(1))
            .copied()
            .unwrap_or(content.len());
        let text = content.get(start..end).unwrap_or_default();
        let runs = self.runs.borrow();
        let runs: Vec<&TapRun> = runs.iter().filter(|run| run.block == block).collect();
        // The run under the finger, else the last one above it: a tap beside
        // a short line or between two lines lands on the nearest text.
        let tapped = runs
            .iter()
            .position(|run| run.layout.bounds().contains(&position))
            .or_else(|| {
                runs.iter()
                    .rposition(|run| run.layout.bounds().top() <= position.y)
            });
        let Some(tapped) = tapped else {
            // Nothing written under the finger, like a rule: the block's end.
            return Hit::Text(start.saturating_add(text.trim_end().len()));
        };
        let Some(run) = runs.get(tapped) else {
            return Hit::Text(start);
        };
        let index = match run.layout.index_for_position(position) {
            Ok(index) => {
                if let Some((_, url)) = run.links.iter().find(|(link, _)| link.contains(&index)) {
                    return Hit::Link(url.clone());
                }
                index
            }
            Err(index) => index,
        };
        let mut rendered: String = runs
            .iter()
            .take(tapped)
            .map(|run| run.text.as_ref())
            .collect();
        let line = run.text.as_ref();
        let mut index = index.min(line.len());
        while !line.is_char_boundary(index) {
            index = index.saturating_sub(1);
        }
        rendered.push_str(line.get(..index).unwrap_or_default());
        Hit::Text(start.saturating_add(source_offset(text, &rendered)))
    }
}

/// The start of each top-level block, which a tap maps into.
pub(super) fn starts(content: &str) -> Rc<Vec<usize>> {
    Rc::new(source::block_starts(content))
}

#[cfg(test)]
mod tests {
    use super::source_offset;

    /// The source with a bar at the offset the rendered prefix maps to.
    fn at(source: &str, rendered: &str) -> String {
        let offset = source_offset(source, rendered);
        format!("{}|{}", &source[..offset], &source[offset..])
    }

    #[test]
    fn a_tap_lands_on_the_same_character_in_the_source() {
        assert_eq!(at("# Weekend plan", "Week"), "# Week|end plan");
        assert_eq!(at("Some **bold** words", "Some bo"), "Some **bo|ld** words");
        assert_eq!(
            at("- [ ] Bread\n- [x] Milk", "BreadMi"),
            "- [ ] Bread\n- [x] Mi|lk"
        );
        assert_eq!(at("1. Walk\n2. Pay", "WalkPa"), "1. Walk\n2. Pa|y");
    }

    #[test]
    fn links_and_line_breaks_keep_the_place() {
        assert_eq!(
            at(
                "to [[Welcome|the welcome note]], with",
                "to the welcome note, w"
            ),
            "to [[Welcome|the welcome note]], w|ith"
        );
        assert_eq!(at("one\ntwo three", "one two t"), "one\ntwo t|hree");
        assert_eq!(
            at("see [docs](https://x.y) now", "see docs n"),
            "see [docs](https://x.y) n|ow"
        );
    }

    #[test]
    fn the_start_and_the_end_of_a_block() {
        assert_eq!(at("> quoted", ""), "|> quoted");
        assert_eq!(at("plain", "plain"), "plain|");
        assert_eq!(at("café au lait", "café a"), "café a|u lait");
    }
}
