//! Native bottom sheets, described once in Rust and drawn by each host:
//! `UIKit`'s sheet presentation on iOS (detents, grabber, drag to dismiss)
//! and a bottom-sheet dialog on Android. The hosts only draw the rows and
//! send back what was done with them, by place: a row chosen, a recent vault
//! removed, a name submitted, or the sheet dismissed.
//!
//! The same goes for the toast, the capsule above the bar that says what
//! just happened and can undo it, and for haptics.
use std::path::PathBuf;

use serde::Serialize;

use super::Command;

/// A pixel icon as rectangles of its grid, for a host to draw at any size:
/// the Datalith icons are a few pixels drawn as squares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PixelIcon {
    pub width: u8,
    pub height: u8,
    /// `[x, y, width, height, opacity in percent]` for each rectangle.
    pub pixels: Vec<[u8; 5]>,
}

/// Reads one of the bundled pixel icons, `icons/<name>.svg`. They are made
/// of `<rect>`s only; anything else in them is ignored.
pub fn pixel_icon(name: &str) -> Option<PixelIcon> {
    use gpui_kit::AssetSource as _;
    let bytes = datalith_ui::assets::DatalithAssets
        .load(&format!("icons/{name}.svg"))
        .ok()??;
    parse_pixels(std::str::from_utf8(&bytes).ok()?)
}

fn attribute<T: std::str::FromStr>(tag: &str, name: &str) -> Option<T> {
    let key = format!(" {name}=\"");
    let (_, rest) = tag.split_once(&key)?;
    rest.split_once('"')?.0.parse().ok()
}

fn parse_pixels(svg: &str) -> Option<PixelIcon> {
    let (header, _) = svg.split_once('>')?;
    let mut icon = PixelIcon {
        width: attribute(header, "width")?,
        height: attribute(header, "height")?,
        pixels: Vec::new(),
    };
    for tag in svg.split("<rect").skip(1) {
        let (tag, _) = tag.split_once('>')?;
        // An opacity such as 0.25, as a whole percentage.
        let opacity: f32 = attribute(tag, "opacity").unwrap_or(1.);
        let percent = format!("{:.0}", (opacity * 100.).clamp(0., 100.))
            .parse()
            .ok()?;
        icon.pixels.push([
            attribute(tag, "x").unwrap_or(0),
            attribute(tag, "y").unwrap_or(0),
            attribute(tag, "width")?,
            attribute(tag, "height")?,
            percent,
        ]);
    }
    Some(icon)
}

/// The theme's colors for a host that draws in them (Android), as ARGB.
/// `UIKit` uses its own system colors, light or dark as the theme is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Palette {
    pub background: i32,
    pub foreground: i32,
    pub muted: i32,
    /// The grabber, and what is disabled.
    pub faint: i32,
    /// Lines between sections.
    pub hairline: i32,
    pub accent: i32,
    pub danger: i32,
    /// A toast's surface: the background, a little toward the text.
    pub raised: i32,
}

/// A color as Android reads it: alpha, red, green, blue.
fn argb(color: gpui_kit::Hsla) -> i32 {
    let rgba: u32 = gpui_kit::Rgba::from(color).into();
    i32::from_be_bytes(rgba.rotate_right(8).to_be_bytes())
}

impl Palette {
    pub fn of(cx: &gpui_kit::App) -> Self {
        use gpui_kit::component::ActiveTheme as _;
        let theme = cx.theme();
        Self {
            background: argb(theme.background),
            foreground: argb(theme.foreground),
            muted: argb(theme.muted_foreground),
            faint: argb(theme.foreground.opacity(0.22)),
            hairline: argb(theme.foreground.opacity(0.1)),
            accent: argb(theme.primary),
            danger: argb(theme.danger),
            raised: argb(theme.background.blend(theme.foreground.opacity(0.08))),
        }
    }
}

/// One row of a sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one row"
)]
pub struct Row {
    pub label: String,
    /// The pixel icon both hosts draw, as a template in the row's tint.
    pub icon: Option<PixelIcon>,
    /// Tinted red, in its own section.
    pub destructive: bool,
    /// The current choice, with a check.
    pub checked: bool,
    /// A check that changes in place, for multi-select options.
    pub toggle: bool,
    /// Shown but inert, as a folder a file already sits in.
    pub disabled: bool,
    /// Shown quieter but still chosen: a vault whose access went stale.
    pub muted: bool,
    /// A lock: read only.
    pub locked: bool,
    /// Can be removed: a swipe left on iOS, a long press on Android.
    pub removable: bool,
    /// Indentation, in levels of a folder tree.
    pub depth: u16,
    /// The pixel marks at the end, in order: a lock, then a check.
    pub trailing: Vec<Mark>,
}

/// A pixel mark at the end of a row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Mark {
    pub icon: PixelIcon,
    /// In the accent color, as a check; otherwise muted, as a lock.
    pub accent: bool,
}

impl Row {
    /// The marks a row ends with: a read-only vault keeps its lock when it
    /// is the current one too.
    fn marks(&self) -> Vec<Mark> {
        [(self.locked, "lock", false), (self.checked, "check", true)]
            .into_iter()
            .filter(|(shown, ..)| *shown)
            .filter_map(|(_, name, accent)| {
                Some(Mark {
                    icon: pixel_icon(name)?,
                    accent,
                })
            })
            .collect()
    }
}

impl Row {
    pub fn command(command: Command) -> Self {
        Self {
            label: command.label().to_owned(),
            icon: command.pixel_icon().and_then(pixel_icon),
            destructive: command.destructive(),
            ..Self::default()
        }
    }
}

/// The text field of a sheet that asks for a name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Field {
    pub value: String,
    /// The part selected when the keyboard comes up, in UTF-16 code units
    /// (what both hosts count in): the name without its extension.
    pub selection: [usize; 2],
    pub placeholder: &'static str,
    /// Said in red under the field, which stays open.
    pub error: Option<String>,
    /// What Return does, on the keyboard's key.
    pub submit: &'static str,
}

/// A sheet as the hosts draw it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Sheet {
    /// Tells this sheet from the one before it, so a late answer from a
    /// sheet already replaced does nothing.
    pub id: u64,
    pub title: Option<String>,
    /// Beside the title: the icon of the item the sheet acts on.
    pub icon: Option<PixelIcon>,
    /// Opens at full height (a folder tree), otherwise at medium height.
    pub large: bool,
    /// Groups of rows, set apart.
    pub sections: Vec<Vec<Row>>,
    pub section_titles: Vec<String>,
    pub field: Option<Field>,
    /// A native date chooser, with an ISO date or an empty initial value.
    pub calendar: Option<String>,
    pub palette: Option<Palette>,
}

impl Sheet {
    /// Gives the sheet what a host that draws in the theme needs: its
    /// colors, and the pixel marks of checked and locked rows.
    pub fn dress(&mut self, cx: &gpui_kit::App) {
        self.palette = Some(Palette::of(cx));
        for row in self.sections.iter_mut().flatten() {
            row.trailing = row.marks();
        }
    }
}

/// What a row does, in the order of the rows of every section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Command(Command, Option<PathBuf>),
    DocumentCommand(datalith_ui::handler::TouchCommand),
    BaseView(String),
    EditNotes(bool),
    ThemeVariant(Option<String>),
    /// A vault opened by its path: the documentation.
    Vault(PathBuf),
    /// A folder opened before, by its grant.
    #[cfg_attr(
        not(any(target_os = "ios", target_os = "android")),
        expect(dead_code, reason = "Folders are granted by the mobile hosts")
    )]
    Recent {
        grant: String,
        id: PathBuf,
    },
    /// The system's folder picker.
    #[cfg_attr(
        not(any(target_os = "ios", target_os = "android")),
        expect(dead_code, reason = "Folders are granted by the mobile hosts")
    )]
    OpenFolder,
    /// The edits that could not be saved, to recover.
    Drafts,
    /// Moves the sheet's item there.
    MoveTo(PathBuf),
}

/// What a sheet is for, with what its answer needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The actions on one item, or on the vault's top level for `None`.
    Actions(Option<PathBuf>),
    Vaults,
    DocumentOptions(PathBuf),
    TaskDate {
        path: PathBuf,
        index: usize,
        description: String,
    },
    NoteMode,
    Variant,
    /// A name for something to create, or for a rename.
    Name(super::files::Naming),
    /// Where to move an item.
    Move(PathBuf),
}

/// The sheet on screen and what Rust needs to answer it.
#[derive(Clone, Debug)]
pub struct Open {
    pub sheet: Sheet,
    pub picks: Vec<Pick>,
    pub purpose: Purpose,
}

impl Open {
    pub const fn new(purpose: Purpose, sheet: Sheet, picks: Vec<Pick>) -> Self {
        Self {
            sheet,
            picks,
            purpose,
        }
    }
}

/// What a host did with the sheet on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "ios", target_os = "android")),
    allow(dead_code, reason = "Sheets are answered by the mobile hosts")
)]
pub enum Event {
    /// The row at this place, counting through every section, was chosen.
    /// The host has dismissed the sheet.
    Row(usize),
    /// A multi-select row changed while its sheet stays open.
    Toggle(usize),
    Date(String),
    /// The row at this place is removed: a recent vault forgotten.
    Remove(usize),
    /// Return in the name field.
    Submit(String),
    /// Dismissed without a choice: dragged down, Back, a tap outside.
    Dismissed,
}

#[cfg_attr(
    not(any(target_os = "ios", target_os = "android")),
    allow(dead_code, reason = "Sheets are answered by the mobile hosts")
)]
impl Event {
    /// Reads an event a host sent: `row`, `remove`, `submit` or `dismiss`.
    pub fn parse(kind: &str, index: i32, text: String) -> Option<Self> {
        let index = usize::try_from(index).ok();
        Some(match kind {
            "row" => Self::Row(index?),
            "toggle" => Self::Toggle(index?),
            "date" => Self::Date(text),
            "remove" => Self::Remove(index?),
            "submit" => Self::Submit(text),
            "dismiss" => Self::Dismissed,
            _ => return None,
        })
    }
}

/// The toast: what just happened, and the one action that undoes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Toast {
    /// Tells this toast's action from an earlier one's.
    pub id: u64,
    pub message: String,
    pub action: Option<&'static str>,
    /// How far above the bottom of the window the toast sits, in points,
    /// clear of a bar the host does not know about (Android's floats in
    /// GPUI). Zero lets the host place it above its own bar.
    pub bottom: f32,
    pub palette: Option<Palette>,
}

/// The feel a host plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    /// A long press recognized, as a row lifts.
    LongPress,
    /// Something done for good: a move, a drop.
    Commit,
    /// A switch flipped, a box checked.
    #[cfg_attr(not(test), expect(dead_code, reason = "Checkboxes come with view 4"))]
    Toggle,
}

impl Haptic {
    /// The number the hosts know it by.
    pub const fn code(self) -> i32 {
        match self {
            Self::LongPress => 0,
            Self::Commit => 1,
            Self::Toggle => 2,
        }
    }
}

/// The UTF-16 range of `name` without its extension: what a rename selects,
/// so typing replaces the name and keeps the type.
pub fn stem_selection(name: &str) -> [usize; 2] {
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .filter(|_| path.extension().is_some() && !name.starts_with('.'))
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    [0, stem.encode_utf16().count()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_icons_read_as_rectangles() -> anyhow::Result<()> {
        let icon = parse_pixels(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="6" viewBox="0 0 7 6"><rect x="1" y="2" width="3" height="1"/><rect x="4" y="2" width="1" height="1" opacity="0.25"/></svg>"#,
        )
        .ok_or_else(|| anyhow::anyhow!("unparsed"))?;
        anyhow::ensure!(icon.width == 7 && icon.height == 6);
        anyhow::ensure!(icon.pixels == [[1, 2, 3, 1, 100], [4, 2, 1, 1, 25]]);
        // Every bundled icon a sheet uses is there and parses.
        for name in [
            "note",
            "todo",
            "base",
            "folder",
            "folder-plus",
            "copy",
            "trash",
            "book",
            "lock",
            "check",
            "rename",
            "documents",
            "folder-open",
            "triangle-alert",
        ] {
            let icon = pixel_icon(name).ok_or_else(|| anyhow::anyhow!("{name}"))?;
            anyhow::ensure!(!icon.pixels.is_empty(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_rename_selects_the_name_without_its_extension() {
        assert_eq!(stem_selection("Welcome.md"), [0, 7]);
        assert_eq!(stem_selection("New Note"), [0, 8]);
        assert_eq!(stem_selection("archive.tar.gz"), [0, 11]);
        assert_eq!(stem_selection(".hidden"), [0, 7]);
        // Counted in UTF-16, as UIKit and Android count.
        assert_eq!(stem_selection("Café 🌱.md"), [0, 7]);
    }

    #[test]
    fn host_events_read_by_kind() {
        assert_eq!(Event::parse("row", 2, String::new()), Some(Event::Row(2)));
        assert_eq!(Event::parse("row", -1, String::new()), None);
        assert_eq!(
            Event::parse("submit", -1, "Ideas".into()),
            Some(Event::Submit("Ideas".into()))
        );
        assert_eq!(
            Event::parse("dismiss", -1, String::new()),
            Some(Event::Dismissed)
        );
        assert_eq!(Event::parse("other", 0, String::new()), None);
        assert_eq!(Haptic::Toggle.code(), 2);
    }

    #[test]
    fn a_sheet_serializes_for_the_hosts() -> anyhow::Result<()> {
        let sheet = Sheet {
            id: 3,
            title: Some("Ideas".into()),
            sections: vec![vec![Row::command(Command::Delete)]],
            ..Sheet::default()
        };
        let json = serde_json::to_value(&sheet)?;
        anyhow::ensure!(json.pointer("/sections/0/0/destructive") == Some(&true.into()));
        anyhow::ensure!(json.pointer("/sections/0/0/icon/width").is_some());
        // The documentation on screen keeps its lock beside its check.
        let docs = Row {
            locked: true,
            checked: true,
            ..Row::default()
        };
        let marks: Vec<bool> = docs.marks().iter().map(|m| m.accent).collect();
        anyhow::ensure!(marks == [false, true], "{marks:?}");
        anyhow::ensure!(Row::default().marks().is_empty());
        anyhow::ensure!(
            json.pointer("/field")
                .is_some_and(serde_json::Value::is_null)
        );
        Ok(())
    }
}
