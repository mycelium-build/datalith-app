use gpui_kit::SharedString;
use gpui_kit::component::IconNamed;

// Pixel-art icons shipped by Datalith.
// Paths that collide with gpui-component's lucide icons override them
// (the same key is resolved by `DatalithAssets::load` before falling back to the component assets),
// and the remaining paths add icons gpui-component does not ship.

macro_rules! icon_asset {
    ($path:literal) => {
        ($path, include_str!(concat!("../../../assets/", $path)))
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatalithIcon {
    Note,
    Book,
    Todo,
    Graph,
    Image,
    File,
    Pen,
    Funnel,
    ArrowUpAz,
    ArrowDownAz,
    Settings,
    Base,
    Link,
    Copy,
    Download,
    Shortcuts,
    Palette,
    Contrast,
}

impl DatalithIcon {
    /// Every icon. `datalith-parity` pins the file each one draws, which Datalith Native must use
    /// for the same concept.
    pub const ALL: [Self; 18] = [
        Self::Note,
        Self::Book,
        Self::Todo,
        Self::Graph,
        Self::Image,
        Self::File,
        Self::Pen,
        Self::Funnel,
        Self::ArrowUpAz,
        Self::ArrowDownAz,
        Self::Settings,
        Self::Base,
        Self::Link,
        Self::Copy,
        Self::Download,
        Self::Shortcuts,
        Self::Palette,
        Self::Contrast,
    ];

    /// The asset this icon draws, `icons/<stem>.svg`.
    #[must_use]
    pub const fn file(self) -> &'static str {
        self.asset().0
    }

    const fn asset(self) -> (&'static str, &'static str) {
        match self {
            Self::Note => icon_asset!("icons/note.svg"),
            Self::Book => icon_asset!("icons/book.svg"),
            Self::Todo => icon_asset!("icons/todo.svg"),
            Self::Graph => icon_asset!("icons/graph.svg"),
            Self::Image => icon_asset!("icons/image.svg"),
            Self::File => icon_asset!("icons/file.svg"),
            Self::Pen => icon_asset!("icons/pen.svg"),
            Self::Funnel => icon_asset!("icons/funnel.svg"),
            Self::ArrowUpAz => icon_asset!("icons/arrow-up-a-z.svg"),
            Self::ArrowDownAz => icon_asset!("icons/arrow-down-a-z.svg"),
            Self::Settings => icon_asset!("icons/gear.svg"),
            Self::Base => icon_asset!("icons/base.svg"),
            Self::Link => icon_asset!("icons/link.svg"),
            Self::Copy => icon_asset!("icons/copy.svg"),
            Self::Download => icon_asset!("icons/download.svg"),
            Self::Shortcuts => icon_asset!("icons/shortcuts.svg"),
            Self::Palette => icon_asset!("icons/palette.svg"),
            Self::Contrast => icon_asset!("icons/contrast.svg"),
        }
    }
}

impl IconNamed for DatalithIcon {
    fn path(self) -> SharedString {
        self.asset().0.into()
    }
}

pub const ICON_ASSETS: &[(&str, &str)] = &[
    // Custom icons, resolved through `DatalithIcon`.
    DatalithIcon::Note.asset(),
    DatalithIcon::Book.asset(),
    DatalithIcon::Todo.asset(),
    DatalithIcon::Graph.asset(),
    DatalithIcon::Image.asset(),
    DatalithIcon::File.asset(),
    DatalithIcon::Pen.asset(),
    DatalithIcon::Funnel.asset(),
    DatalithIcon::ArrowUpAz.asset(),
    DatalithIcon::ArrowDownAz.asset(),
    DatalithIcon::Settings.asset(),
    DatalithIcon::Base.asset(),
    DatalithIcon::Link.asset(),
    DatalithIcon::Copy.asset(),
    DatalithIcon::Download.asset(),
    DatalithIcon::Shortcuts.asset(),
    DatalithIcon::Palette.asset(),
    DatalithIcon::Contrast.asset(),
    // Overrides of gpui-component's lucide icons.
    icon_asset!("icons/menu.svg"),
    icon_asset!("icons/search.svg"),
    icon_asset!("icons/layout-dashboard.svg"),
    icon_asset!("icons/folder.svg"),
    icon_asset!("icons/folder-open.svg"),
    icon_asset!("icons/arrow-up.svg"),
    icon_asset!("icons/arrow-down.svg"),
    icon_asset!("icons/arrow-left.svg"),
    icon_asset!("icons/arrow-right.svg"),
    icon_asset!("icons/chevron-up.svg"),
    icon_asset!("icons/chevron-down.svg"),
    icon_asset!("icons/chevron-left.svg"),
    icon_asset!("icons/chevron-right.svg"),
    icon_asset!("icons/plus.svg"),
    icon_asset!("icons/close.svg"),
    icon_asset!("icons/undo.svg"),
    icon_asset!("icons/triangle-alert.svg"),
    icon_asset!("icons/check.svg"),
    icon_asset!("icons/ellipsis.svg"),
    icon_asset!("icons/sun.svg"),
    icon_asset!("icons/moon.svg"),
    icon_asset!("icons/eye.svg"),
    icon_asset!("icons/inbox.svg"),
];
