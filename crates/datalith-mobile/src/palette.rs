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
    pub warning: u32,
    pub highlight: u32,
    pub danger: u32,
    pub prio_a_ink: u32,
    pub prio_b_ink: u32,
    pub prio_c_ink: u32,
    pub prio_d_ink: u32,
    pub prio_e_ink: u32,
}

use crate::{VaultError, read_settings, set_setting};

mod personal;
pub use personal::*;

struct Inputs<'a> {
    family: &'a str,
    name: &'a str,
    dark: bool,
    square: bool,
    surface: u32,
    sunken: u32,
    bar: u32,
    text: u32,
    muted: u32,
    link: u32,
    accent: u32,
    on_accent: u32,
    border: u32,
    hairline: u32,
    selection: u32,
    secondary: u32,
    pressed: Option<u32>,
    red: u32,
    yellow: u32,
    warning: u32,
    danger: u32,
    green: u32,
    cyan: u32,
    blue: u32,
}

include!(concat!(env!("OUT_DIR"), "/palette.rs"));

#[derive(Clone, Debug, uniffi::Record)]
pub struct ThemeVariant {
    pub family: String,
    pub name: String,
    pub dark: bool,
    pub square: bool,
    pub colors: Palette,
    pub on_accent_contrast: f64,
    pub link_contrast: f64,
    /// Alternative foreground for small labels when the theme pair falls below 4.5.
    pub readable_on_accent: u32,
    pub readable_link: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ThemeChoice {
    pub variant: ThemeVariant,
    pub saved: Option<String>,
    pub message: Option<String>,
}

fn contrast(a: u32, b: u32) -> f64 {
    fn luminance(color: u32) -> f64 {
        let [r, g, b, _] = color.to_be_bytes();
        let linear = |x: u8| {
            let v = f64::from(x) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126_f64.mul_add(linear(r), 0.7152_f64.mul_add(linear(g), 0.0722 * linear(b)))
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn readable(fg: u32, bg: u32) -> u32 {
    if contrast(fg, bg) >= 4.5 {
        fg
    } else if contrast(255, bg) > contrast(u32::MAX, bg) {
        255
    } else {
        u32::MAX
    }
}

#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn rgb([r, g, b]: [f64; 3]) -> u32 {
    let [r, g, b] = [r, g, b].map(|x| x.round() as u8);
    u32::from_be_bytes([r, g, b, 255])
}

fn channels(c: u32) -> [f64; 3] {
    let [r, g, b, _] = c.to_be_bytes();
    [r, g, b].map(f64::from)
}

fn mix(from: u32, to: u32, t: f64) -> u32 {
    let [r, g, b] = channels(from);
    let [red, green, blue] = channels(to);
    rgb([
        (red - r).mul_add(t, r),
        (green - g).mul_add(t, g),
        (blue - b).mul_add(t, b),
    ])
}

// GPUI's secondary_active fallback scales HSL lightness, preserving hue and saturation.
fn pressed(secondary: u32, dark: bool) -> u32 {
    let [r, g, b] = channels(secondary);
    let l = r.min(g).min(b).midpoint(r.max(g).max(b));
    let target = l * if dark { 0.8 } else { 0.9 };
    let scale = target.min(255. - target) / l.min(255. - l).max(f64::EPSILON);
    rgb([r, g, b].map(|v| (v - l).mul_add(scale, target).floor()))
}

impl Inputs<'_> {
    fn variant(&self) -> ThemeVariant {
        // Quantize the 10% blend steps and 18% priority tint to eight-bit alpha.
        let floor = |color, bg| {
            (0..=10)
                .map(|i| {
                    mix(
                        color,
                        self.text,
                        (f64::from(i) * 25.5).round_ties_even() / 255.,
                    )
                })
                .find(|c| contrast(*c, bg) >= 4.5)
                .unwrap_or(self.text)
        };
        let ink = |color| floor(color, mix(self.surface, color, 46. / 255.));
        let colors = Palette {
            surface: self.surface,
            surface_sunken: self.sunken,
            surface_bar: self.bar,
            text: self.text,
            border: self.border,
            pressed: self
                .pressed
                .unwrap_or_else(|| pressed(self.secondary, self.dark)),
            accent: self.accent,
            text_on_accent: self.on_accent,
            text_muted: floor(
                self.muted,
                mix(
                    self.surface,
                    self.sunken,
                    f64::from(self.sunken & 255) / 255.,
                ),
            ),
            text_link: floor(self.link, self.surface),
            hairline: self.hairline,
            selection: self.selection,
            warning: self.warning,
            highlight: (self.yellow & 0xffff_ff00) | 0x59,
            danger: self.danger,
            prio_a_ink: ink(self.red),
            prio_b_ink: ink(self.yellow),
            prio_c_ink: ink(self.green),
            prio_d_ink: ink(self.cyan),
            prio_e_ink: ink(self.blue),
        };
        ThemeVariant {
            family: self.family.into(),
            name: self.name.into(),
            dark: self.dark,
            square: self.square,
            colors,
            on_accent_contrast: contrast(self.on_accent, self.accent),
            link_contrast: contrast(colors.text_link, self.surface),
            readable_on_accent: readable(self.on_accent, self.accent),
            readable_link: readable(colors.text_link, self.surface),
        }
    }
}

#[uniffi::export]
#[must_use]
pub fn built_in_themes() -> Vec<ThemeVariant> {
    BUILT_INS.iter().map(Inputs::variant).collect()
}

const fn key(dark: bool) -> &'static str {
    if dark { "darkTheme" } else { "lightTheme" }
}

#[allow(
    clippy::expect_used,
    reason = "Both defaults are required bundled assets, verified in design tests"
)]
fn default_theme(dark: bool) -> &'static Inputs<'static> {
    BUILT_INS
        .iter()
        .find(|t| t.family == "Datalith" && t.dark == dark)
        .expect("bundled Datalith theme")
}

fn find_theme(dark: bool, name: &str) -> Result<Option<ThemeVariant>, VaultError> {
    if let Some(theme) = BUILT_INS.iter().find(|t| t.dark == dark && t.name == name) {
        return Ok(Some(theme.variant()));
    }
    Ok(personal_themes()?
        .into_iter()
        .flat_map(|t| t.variants)
        .find(|v| v.dark == dark && v.name == name))
}

/// The default before private settings become available.
#[uniffi::export]
#[must_use]
pub fn palette(dark: bool) -> Palette {
    default_theme(dark).variant().colors
}

/// # Errors
/// Invalid or unreadable preferences remain untouched.
#[uniffi::export]
pub fn current_theme(dark: bool) -> Result<ThemeChoice, VaultError> {
    let saved = read_settings()?.remove(key(dark));
    let selected = saved
        .as_ref()
        .map(|name| find_theme(dark, name))
        .transpose()?
        .flatten();
    let message = saved
        .as_ref()
        .filter(|_| selected.is_none())
        .map(|name| format!("Saved theme “{name}” is not available"));
    Ok(ThemeChoice {
        variant: selected.unwrap_or_else(|| default_theme(dark).variant()),
        saved,
        message,
    })
}

/// # Errors
/// Rejects unavailable variants, stale selections and storage failures.
#[uniffi::export]
pub fn choose_theme(dark: bool, expected: Option<String>, name: String) -> Result<(), VaultError> {
    if find_theme(dark, &name)?.is_none() {
        return Err(VaultError::Unavailable);
    }
    set_setting(key(dark).into(), expected, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_matches_keep_body_text_readable() {
        for dark in [false, true] {
            let colors = palette(dark);
            assert_eq!(colors.highlight & 255, 0x59);
            let marked = mix(colors.surface, colors.highlight, 89. / 255.);
            assert!(contrast(colors.text, marked) >= 4.5);
        }
    }

    #[test]
    fn small_text_has_a_readable_option() {
        for variant in built_in_themes() {
            assert!(contrast(variant.readable_link, variant.colors.surface) >= 4.5);
            assert!(contrast(variant.readable_on_accent, variant.colors.accent) >= 4.5);
            if variant.name == "Datalith Light" {
                assert!((3.2..3.4).contains(&variant.on_accent_contrast));
            }
            if variant.name == "Everforest Light" {
                // Theme::apply_config on the original Everforest Light JSON.
                assert_eq!(variant.colors.pressed, 0xdfd8_baff);
            }
        }
    }
}
