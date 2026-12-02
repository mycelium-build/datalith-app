//! Back means "return to where I came from". Moving up the folder tree is a
//! separate gesture (the folder header), so the two never share a label.

/// What the touch workspace currently shows in its main pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Folder,
    Document,
    Deleted,
    Page,
}

/// How a foldable holds the window. Half open, its two halves are two
/// surfaces at an angle, and nothing should be laid across the fold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// One flat surface: any other device, or a foldable closed or fully open.
    Flat,
    /// Half open with the fold upright, like a book: two pages side by side.
    Book,
    /// Half open with the fold level, like a laptop: a screen above a desk.
    Tabletop,
}

impl Fold {
    /// The fold of a window `width` by `height`, half open or not. The fold
    /// runs across the middle of the longer side.
    pub fn of(half_open: bool, width: f32, height: f32) -> Self {
        match (half_open, width > height) {
            (false, _) => Self::Flat,
            (true, true) => Self::Book,
            (true, false) => Self::Tabletop,
        }
    }
}

/// Which panes a window shows, and whether the browser can be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panes {
    /// The browser and the document are both on screen.
    pub split: bool,
    /// The browser is on screen.
    pub browser: bool,
    /// The person may hide the browser: it shares a flat screen with the
    /// document. Half open, each keeps its own half.
    pub hideable: bool,
}

impl Panes {
    /// `wide`: a flat window has room for the browser beside the document.
    pub const fn new(fold: Fold, wide: bool, surface: Surface, sidebar_hidden: bool) -> Self {
        let browsing = matches!(
            surface,
            Surface::Folder | Surface::Document | Surface::Deleted
        );
        match fold {
            Fold::Book | Fold::Tabletop => Self {
                split: true,
                browser: true,
                hideable: false,
            },
            Fold::Flat if wide => Self {
                split: true,
                browser: browsing && !sidebar_hidden,
                hideable: true,
            },
            Fold::Flat => Self {
                split: false,
                browser: false,
                hideable: false,
            },
        }
    }
}

/// Visited places, persisted with the session so Back survives a relaunch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History<T> {
    pub backward: Vec<T>,
    pub forward: Vec<T>,
}

impl<T: PartialEq> History<T> {
    /// Records leaving `previous` for `current`. A new navigation forgets the
    /// places that Forward could have returned to.
    pub fn record(&mut self, previous: Option<T>, current: Option<&T>) {
        if let Some(previous) = previous
            && Some(&previous) != current
        {
            self.backward.push(previous);
            self.forward.clear();
        }
    }

    /// Pops places in the requested direction until `visit` accepts one,
    /// then stores `current` on the opposite stack. Places that can no longer
    /// be visited are dropped.
    pub fn step(
        &mut self,
        forward: bool,
        current: Option<T>,
        mut visit: impl FnMut(&T) -> bool,
    ) -> bool {
        loop {
            let next = if forward {
                self.forward.pop()
            } else {
                self.backward.pop()
            };
            let Some(next) = next else { return false };
            if visit(&next) {
                if let Some(current) = current {
                    if forward {
                        self.backward.push(current);
                    } else {
                        self.forward.push(current);
                    }
                }
                return true;
            }
        }
    }

    /// Whether a step in the requested direction would arrive somewhere:
    /// whether any remembered place can still be visited. A button offered
    /// on the count alone would do nothing once its places were deleted,
    /// renamed or moved.
    pub fn reaches(&self, forward: bool, visitable: impl FnMut(&T) -> bool) -> bool {
        let places = if forward {
            &self.forward
        } else {
            &self.backward
        };
        places.iter().any(visitable)
    }

    pub fn clear(&mut self) {
        self.backward.clear();
        self.forward.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{Fold, History, Panes, Surface};

    #[test]
    fn a_half_open_foldable_keeps_each_pane_on_its_half() {
        assert_eq!(Fold::of(false, 951., 669.), Fold::Flat);
        assert_eq!(Fold::of(true, 951., 669.), Fold::Book);
        assert_eq!(Fold::of(true, 669., 951.), Fold::Tabletop);
        for fold in [Fold::Book, Fold::Tabletop] {
            for surface in [Surface::Folder, Surface::Document, Surface::Page] {
                let panes = Panes::new(fold, false, surface, true);
                assert!(panes.split && panes.browser && !panes.hideable);
            }
        }
    }

    #[test]
    fn the_browser_is_a_drawer_when_compact_and_toggles_on_a_wide_flat_screen() {
        let wide = |surface, hidden| Panes::new(Fold::Flat, true, surface, hidden);
        assert!(wide(Surface::Document, false).browser);
        assert!(!wide(Surface::Document, true).browser);
        assert!(!wide(Surface::Folder, true).browser);
        assert!(!wide(Surface::Page, false).browser, "a page covers both");
        assert!(wide(Surface::Document, true).hideable);
        let compact = |surface| Panes::new(Fold::Flat, false, surface, false);
        assert!(!compact(Surface::Folder).browser && !compact(Surface::Folder).split);
        assert!(!compact(Surface::Document).browser && !compact(Surface::Document).hideable);
    }

    #[test]
    fn a_new_navigation_clears_forward() {
        let mut history = History::default();
        history.record(Some("root"), Some(&"note"));
        assert!(history.step(false, Some("note"), |_| true));
        assert_eq!(history.forward, ["note"]);
        history.record(Some("root"), Some(&"other"));
        assert!(!history.reaches(true, |_| true));
        assert_eq!(history.backward, ["root"]);
    }

    #[test]
    fn staying_in_place_is_not_a_step() {
        let mut history = History::default();
        history.record(Some("root"), Some(&"root"));
        assert!(!history.reaches(false, |_| true));
    }

    #[test]
    fn back_skips_places_that_disappeared() {
        let mut history = History::default();
        history.record(Some("root"), Some(&"deleted"));
        history.record(Some("deleted"), Some(&"note"));
        let mut visited = Vec::new();
        assert!(history.step(false, Some("note"), |place| {
            visited.push(*place);
            *place != "deleted"
        }));
        assert_eq!(visited, ["deleted", "root"]);
        assert_eq!(history.forward, ["note"]);
        assert!(!history.reaches(false, |_| true));
    }

    #[test]
    fn a_direction_is_offered_only_while_a_place_can_be_visited() {
        let mut history = History::default();
        assert!(!history.reaches(false, |_| true) && !history.reaches(true, |_| true));
        history.record(Some("root"), Some(&"renamed"));
        history.record(Some("renamed"), Some(&"note"));
        // The note in between was renamed: Back still reaches the root.
        assert!(history.reaches(false, |place| *place != "renamed"));
        // Every remembered place is gone, as after deleting them: no Back,
        // and a step taken anyway arrives nowhere and forgets them.
        assert!(!history.reaches(false, |_| false));
        assert!(!history.step(false, Some("note"), |_| false));
        assert!(history.backward.is_empty() && history.forward.is_empty());
        // Going back makes Forward reachable, until its place disappears.
        history.record(Some("root"), Some(&"note"));
        assert!(history.step(false, Some("note"), |_| true));
        assert!(history.reaches(true, |_| true));
        assert!(!history.reaches(true, |place| *place != "note"));
        // Switching vaults clears both directions.
        history.clear();
        assert!(!history.reaches(false, |_| true) && !history.reaches(true, |_| true));
    }

    #[test]
    fn forward_redoes_each_step_back_until_a_new_link_is_followed() {
        let mut history = History::default();
        history.record(Some("a"), Some(&"b"));
        history.record(Some("b"), Some(&"c"));
        // No step undone yet: Back only.
        assert!(history.reaches(false, |_| true) && !history.reaches(true, |_| true));
        let mut place = "c";
        for expected in ["b", "a"] {
            assert!(history.step(false, Some(place), |p| {
                place = p;
                true
            }));
            assert_eq!(place, expected);
        }
        // At the first place: Forward only, and it redoes both steps.
        assert!(!history.reaches(false, |_| true) && history.reaches(true, |_| true));
        assert!(history.step(true, Some(place), |p| {
            place = p;
            true
        }));
        assert_eq!(place, "b");
        assert!(history.reaches(false, |_| true) && history.reaches(true, |_| true));
        // A new link from there forgets what Forward could redo.
        history.record(Some("b"), Some(&"d"));
        assert!(!history.reaches(true, |_| true));
        assert_eq!(history.backward, ["a", "b"]);
    }

    #[test]
    fn direct_open_preserves_both_stacks_without_recording_the_departure() {
        let mut history = History::default();
        history.record(Some("a"), Some(&"b"));
        history.record(Some("b"), Some(&"c"));
        assert!(history.step(false, Some("c"), |_| true));
        history.record(None, Some(&"search result"));
        assert_eq!(history.backward, ["a"]);
        assert_eq!(history.forward, ["c"]);
    }

    #[test]
    fn back_then_forward_returns_to_the_same_place() {
        let mut history = History::default();
        history.record(Some("results"), Some(&"note"));
        let mut place = "note";
        assert!(history.step(false, Some(place), |p| {
            place = p;
            true
        }));
        assert_eq!(place, "results");
        assert!(history.step(true, Some(place), |p| {
            place = p;
            true
        }));
        assert_eq!(place, "note");
        assert_eq!(history.backward, ["results"]);
    }
}
