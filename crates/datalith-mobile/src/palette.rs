//! Colours come from the themes of `assets/themes`, as on the desktop. Until the theme is a
//! setting, the apps use Datalith Light or Datalith Dark, following the system appearance.

/// The colour roles of the design system that the apps use, as `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Palette {
    pub surface: u32,
    pub surface_sunken: u32,
    pub text: u32,
    pub border: u32,
    pub pressed: u32,
    pub accent: u32,
    pub text_on_accent: u32,
    pub surface_bar: u32,
    pub text_muted: u32,
    pub text_link: u32,
    pub hairline: u32,
    pub selection: u32,
    pub prio_a_ink: u32,
    pub prio_b_ink: u32,
    pub prio_c_ink: u32,
    pub prio_d_ink: u32,
    pub prio_e_ink: u32,
}

// `LIGHT` and `DARK`, resolved by build.rs.
include!(concat!(env!("OUT_DIR"), "/palette.rs"));

#[uniffi::export]
#[must_use]
pub const fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}
