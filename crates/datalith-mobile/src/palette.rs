//! Colours come from the themes of `assets/themes`, as on the desktop. Until the theme is a
//! setting, the apps use Datalith Light or Datalith Dark, following the system appearance.

/// The colour roles the apps may use, as `0xRRGGBBAA`, named after their theme keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Palette {
    pub background: u32,
    pub foreground: u32,
    pub primary_background: u32,
    pub primary_foreground: u32,
}

// `LIGHT` and `DARK`, read from assets/themes/datalith.json by build.rs.
include!(concat!(env!("OUT_DIR"), "/palette.rs"));

#[uniffi::export]
#[must_use]
pub const fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}
