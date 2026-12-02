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
    Check => "check",
    /// The Task key of the keyboard bar.
    Checkbox => "checkbox",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    Close => "close",
    Contrast => "contrast",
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
    use super::IconId;

    #[test]
    fn stems_are_sorted_and_unique() {
        let stems: Vec<_> = IconId::ALL.iter().map(|icon| icon.stem()).collect();
        let mut sorted = stems.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(stems, sorted);
    }
}
