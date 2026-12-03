//! The pixel icons the shells draw (architecture §12.8).
//!
//! Every icon is a 7×7 pixel-art file of the desktop's `assets/icons`: `<stem>.txt` is the
//! drawing and `<stem>.svg` its conversion by `uv run scripts/txt2svg.py`. Each `IconId` embeds
//! its SVG, so an id with no file does not compile, as `datalith_ui::icons` does for the desktop.
//!
//! The shells never hold a copy: `tools/mobile-assets` reads the list from
//! `fixtures/parity/manifest.json` (written from [`IconId::ALL`]) and generates the iOS image sets,
//! the Android vector drawables and the `IconId` → resource mapping of each app at build time.

macro_rules! icons {
    ($($(#[$doc:meta])* $variant:ident => $stem:literal,)+) => {
        /// A pixel icon of `assets/icons`, named after its file stem.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
        pub enum IconId {
            $($(#[$doc])* $variant,)+
        }

        impl IconId {
            /// Every icon, in declaration order (alphabetical by stem).
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The file stem in `assets/icons`, which is also the resource name on iOS
            /// (`-` becomes `_` on Android).
            #[must_use]
            pub const fn stem(self) -> &'static str {
                match self {
                    $(Self::$variant => $stem,)+
                }
            }

            /// The variant's name, as `fixtures/parity/manifest.json` records it.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }

            /// The SVG of `assets/icons/<stem>.svg`.
            #[must_use]
            pub const fn svg(self) -> &'static str {
                match self {
                    $(Self::$variant => include_str!(concat!("../../../assets/icons/", $stem, ".svg")),)+
                }
            }
        }
    };
}

/// The cells on each side of every icon.
pub const ICON_CELLS: u32 = 7;

/// The side, in physical pixels, of an icon drawn at about `points` on a `scale`× screen, with the
/// system text size at `text_scale` times its default.
///
/// `points` are points on iOS and dp on Android, the size at the default text size: the icon grows
/// with the text beside it. `text_scale` is how the platform scales text of that nominal size (iOS:
/// `UIFontMetrics.scaledValue(for: points) / points`; Android: `points.sp.toDp() / points`, which
/// carries Android 14's non-linear font scaling); pass 1 for an icon that must not follow the text.
///
/// The rule on both platforms: bar glyphs (toolbars, bottom bars, the keyboard bar) pass 1 and keep
/// a fixed size, as system bar buttons do; content icons (lists, rows, empty states, inline
/// checkmarks) pass the system text scale.
/// The side is the nearest whole multiple of [`ICON_CELLS`] pixels (a half rounds up), at least
/// one pixel per cell, so every cell covers whole pixels and no edge is blended. A shell centres
/// the icon at that size on whole pixels and keeps its own touch target, which does not follow the
/// icon (architecture §12.8).
#[uniffi::export]
#[must_use]
pub fn icon_pixels(points: f64, scale: f64, text_scale: f64) -> u32 {
    let text_scale = if text_scale.is_finite() && text_scale > 0.0 {
        text_scale
    } else {
        1.0
    };
    // `round` takes a half away from zero: up, for the positive sizes that matter.
    let cells = (points * text_scale * scale / f64::from(ICON_CELLS)).round();
    let cells = if cells.is_nan() {
        1.0
    } else {
        cells.clamp(1.0, 1024.0)
    };
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole number clamped to 1..=1024 above"
    )]
    let cells = cells as u32;
    cells.saturating_mul(ICON_CELLS)
}

icons! {
    ArrowDown => "arrow-down",
    ArrowDownAz => "arrow-down-a-z",
    ArrowLeft => "arrow-left",
    ArrowRight => "arrow-right",
    ArrowUp => "arrow-up",
    ArrowUpAz => "arrow-up-a-z",
    ArrowUpRight => "arrow-up-right",
    Base => "base",
    Bold => "bold",
    Book => "book",
    Check => "check",
    /// The Task key of the keyboard bar.
    Checkbox => "checkbox",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    Close => "close",
    Contrast => "contrast",
    Copy => "copy",
    Download => "download",
    Eye => "eye",
    File => "file",
    Folder => "folder",
    FolderOpen => "folder-open",
    FolderPlus => "folder-plus",
    Funnel => "funnel",
    /// Settings, as on the desktop.
    Gear => "gear",
    Graph => "graph",
    Heading => "heading",
    Image => "image",
    Inbox => "inbox",
    Indent => "indent",
    Italic => "italic",
    LayoutDashboard => "layout-dashboard",
    Link => "link",
    Lock => "lock",
    /// Fit, as on the desktop.
    Maximize => "maximize",
    Menu => "menu",
    Moon => "moon",
    Note => "note",
    NotePlus => "note-plus",
    Outdent => "outdent",
    Pen => "pen",
    Plus => "plus",
    Redo => "redo",
    Search => "search",
    Share => "share",
    Sidebar => "sidebar",
    Sun => "sun",
    /// Find in the graph.
    Target => "target",
    Todo => "todo",
    Trash => "trash",
    /// Warnings, as on the desktop.
    TriangleAlert => "triangle-alert",
    Undo => "undo",
}

#[cfg(test)]
mod tests {
    use super::{IconId, icon_pixels};

    #[test]
    fn icon_pixels_snaps_to_whole_cells() {
        // 16 pt or dp at common densities: 1×, 2×, 2.625× (420 dpi), 3×, 3.5×.
        assert_eq!(icon_pixels(16.0, 1.0, 1.0), 14);
        assert_eq!(icon_pixels(16.0, 2.0, 1.0), 35);
        assert_eq!(icon_pixels(16.0, 2.625, 1.0), 42);
        assert_eq!(icon_pixels(16.0, 3.0, 1.0), 49);
        assert_eq!(icon_pixels(16.0, 3.5, 1.0), 56);
        assert_eq!(icon_pixels(21.0, 3.0, 1.0), 63);
        assert_eq!(icon_pixels(1.0, 1.0, 1.0), 7);
        assert_eq!(icon_pixels(f64::NAN, 2.0, 1.0), 7);
        assert_eq!(icon_pixels(-4.0, 2.0, 1.0), 7);
        assert_eq!(icon_pixels(f64::INFINITY, 2.0, 1.0), 7168);
        // A half cell rounds up: 16 × 1.96875 / 7 = 4.5 cells, so 5.
        assert_eq!(icon_pixels(16.0, 1.968_75, 1.0), 35);
    }

    #[test]
    fn icon_pixels_follow_the_text_size() {
        // iOS's largest standard size (body 23 / 17) and Android's 2× font scale.
        assert_eq!(icon_pixels(16.0, 3.0, 23.0 / 17.0), 63);
        assert_eq!(icon_pixels(16.0, 2.625, 2.0), 84);
        assert_eq!(icon_pixels(16.0, 3.0, 0.82), 42);
        // A text scale that is not a positive number leaves the size alone.
        for text_scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(icon_pixels(16.0, 3.0, text_scale), 49);
        }
    }

    #[test]
    fn stems_are_sorted_and_unique() {
        let stems: Vec<_> = IconId::ALL.iter().map(|icon| icon.stem()).collect();
        let mut sorted = stems.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(stems, sorted);
    }
}
