//! Mobile theme files remain private. Names from JSON never become file paths.
use super::{Inputs, ThemeVariant, built_in_themes};
use crate::{VaultError, documentation::DATA_DIR};
use datalith_vault::file_ops::write_atomic;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, sync::Arc};

const MAX_BYTES: u32 = 1_048_576;
const MAX_VARIANTS: usize = 64;

#[derive(uniffi::Record)]
pub struct PersonalTheme {
    pub family: String,
    pub variants: Vec<ThemeVariant>,
    pub ignored: Vec<String>,
    pub revision: String,
}

#[derive(uniffi::Object)]
pub struct DeletedTheme {
    data: Vec<u8>,
}

#[uniffi::export]
impl DeletedTheme {
    /// # Errors
    /// Never replace a new family, even if it reuses the deleted name.
    pub fn undo(&self) -> Result<PersonalTheme, VaultError> {
        install(&self.data, false)
    }
}

fn directory() -> Result<PathBuf, VaultError> {
    DATA_DIR
        .get()
        .filter(|p| p.is_absolute())
        .map(|p| p.join("mobile-themes"))
        .ok_or(VaultError::Unavailable)
}

fn lock() -> Result<fs::File, VaultError> {
    let dir = directory()?;
    fs::create_dir_all(&dir).map_err(|_| VaultError::Unavailable)?;
    let file = fs::File::create(dir.join(".writer")).map_err(|_| VaultError::Unavailable)?;
    file.try_lock().map_err(|_| VaultError::Conflict)?;
    Ok(file)
}

fn revision(data: &[u8]) -> Result<String, VaultError> {
    use std::fmt::Write as _;
    let mut key = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(key, "{byte:02x}").map_err(|_| VaultError::Unavailable)?;
    }
    Ok(key)
}

#[uniffi::export]
#[must_use]
pub const fn theme_import_limit() -> u32 {
    MAX_BYTES
}

/// # Errors
/// A malformed, oversized or inaccessible private file cannot be used.
#[uniffi::export]
pub fn personal_themes() -> Result<Vec<PersonalTheme>, VaultError> {
    let dir = directory()?;
    if !dir.try_exists().map_err(|_| VaultError::Unavailable)? {
        return Ok(vec![]);
    }
    let mut themes = vec![];
    for entry in fs::read_dir(dir).map_err(|_| VaultError::Unavailable)? {
        let path = entry.map_err(|_| VaultError::Unavailable)?.path();
        if path.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let meta = path
            .symlink_metadata()
            .map_err(|_| VaultError::Unavailable)?;
        if !meta.is_file() || meta.len() > u64::from(MAX_BYTES) {
            return Err(VaultError::Unavailable);
        }
        let data = fs::read(path).map_err(|_| VaultError::Unavailable)?;
        themes.push(parse(&data, &[], false)?.0);
    }
    themes.sort_by(|a, b| a.family.cmp(&b.family));
    Ok(themes)
}

/// # Errors
/// Reject malformed JSON, over-limit families and names that cannot be made unique.
#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI maps owned bytes to Kotlin ByteArray"
)]
pub fn import_theme(data: Vec<u8>) -> Result<PersonalTheme, VaultError> {
    install(&data, true)
}

fn install(data: &[u8], copy: bool) -> Result<PersonalTheme, VaultError> {
    let _guard = lock()?;
    let mut available = built_in_themes();
    available.extend(personal_themes()?.into_iter().flat_map(|t| t.variants));
    let (theme, bytes) = parse(data, &available, copy)?;
    let path = directory()?.join(format!("{}.json", theme.revision));
    if path.try_exists().map_err(|_| VaultError::Unavailable)? {
        return Err(VaultError::Conflict);
    }
    write_atomic(&path, &bytes).map_err(|_| VaultError::Unavailable)?;
    Ok(theme)
}

/// # Errors
/// Only delete the exact private theme that the caller saw.
#[uniffi::export]
pub fn delete_theme(family: &str, expected: &str) -> Result<Arc<DeletedTheme>, VaultError> {
    let _guard = lock()?;
    let theme = personal_themes()?
        .into_iter()
        .find(|t| t.family == family && t.revision == expected)
        .ok_or(VaultError::Conflict)?;
    let path = directory()?.join(format!("{}.json", theme.revision));
    let data = fs::read(&path).map_err(|_| VaultError::Unavailable)?;
    if revision(&data)? != expected {
        return Err(VaultError::Conflict);
    }
    fs::remove_file(path).map_err(|_| VaultError::Unavailable)?;
    Ok(Arc::new(DeletedTheme { data }))
}

fn parse(
    data: &[u8],
    existing: &[ThemeVariant],
    copy: bool,
) -> Result<(PersonalTheme, Vec<u8>), VaultError> {
    let max = usize::try_from(MAX_BYTES).unwrap_or_default();
    if data.len() > max {
        return Err(VaultError::Unavailable);
    }
    let mut document: Value = serde_json::from_slice(data).map_err(|_| VaultError::Unavailable)?;
    if !document.is_object() {
        document = serde_json::json!({});
    }
    let obj = document.as_object_mut().ok_or(VaultError::Unavailable)?;
    let (name, family) = family_name(obj.get("name"), existing, copy)?;
    obj.insert("name".into(), family.clone().into());
    let themes = obj.entry("themes").or_insert_with(|| Value::Array(vec![]));
    if !themes.is_array() {
        *themes = Value::Array(vec![]);
    }
    let list = themes.as_array_mut().ok_or(VaultError::Unavailable)?;
    if list.len() > MAX_VARIANTS {
        return Err(VaultError::Unavailable);
    }
    if list.is_empty() {
        list.push(serde_json::json!({}));
    }
    let multi = list.len() > 1;
    let mut variants = Vec::<ThemeVariant>::new();
    let mut ignored = vec![];
    let mut seen = std::collections::HashSet::new();
    for (i, item) in list.iter_mut().enumerate() {
        if !item.is_object() {
            *item = serde_json::json!({});
        }
        let variant = item.as_object_mut().ok_or(VaultError::Unavailable)?;
        let raw = variant
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let mut label = if raw.is_empty() {
            if multi {
                format!("{family} Variant {}", i.saturating_add(1))
            } else {
                family.clone()
            }
        } else if family == name {
            raw.to_owned()
        } else {
            format!("{family}{}", raw.strip_prefix(&name).unwrap_or(raw))
        };
        if !seen.insert(label.to_ascii_lowercase())
            || existing.iter().any(|v| v.name.eq_ignore_ascii_case(&label))
        {
            return Err(VaultError::Conflict);
        }
        let valid = (!multi && label == family)
            || label
                .strip_prefix(&family)
                .and_then(|s| s.strip_prefix(' '))
                .is_some_and(|s| !s.trim().is_empty());
        let taken = |s: &str| {
            existing
                .iter()
                .chain(&variants)
                .any(|v| v.name.eq_ignore_ascii_case(s))
        };
        if !valid || taken(&label) {
            label = (1..=existing
                .len()
                .saturating_add(variants.len())
                .saturating_add(1))
                .map(|n| {
                    if multi || n > 1 {
                        format!("{family} Variant {n}")
                    } else {
                        family.clone()
                    }
                })
                .find(|s| !taken(s))
                .ok_or(VaultError::Conflict)?;
        }
        if label.len() > 1024 {
            return Err(VaultError::Unavailable);
        }
        variant.insert("name".into(), label.clone().into());
        variants.push(resolve(&family, &label, item, &mut ignored));
    }
    let bytes = serde_json::to_vec(&document).map_err(|_| VaultError::Unavailable)?;
    if bytes.len() > max {
        return Err(VaultError::Unavailable);
    }
    Ok((
        PersonalTheme {
            family,
            variants,
            ignored,
            revision: revision(&bytes)?,
        },
        bytes,
    ))
}

fn family_name(
    input: Option<&Value>,
    existing: &[ThemeVariant],
    copy: bool,
) -> Result<(String, String), VaultError> {
    let name = input
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled theme")
        .to_owned();
    let mut family = name.clone();
    let mut suffix = 1u64;
    while existing
        .iter()
        .any(|t| t.family.eq_ignore_ascii_case(&family))
    {
        if !copy {
            return Err(VaultError::Conflict);
        }
        family = if suffix == 1 {
            format!("{name} - Copy")
        } else {
            format!("{name} - Copy {suffix}")
        };
        suffix = suffix.saturating_add(1);
    }
    if family.len() > 1000 {
        return Err(VaultError::Unavailable);
    }
    Ok((name, family))
}

fn resolve(family: &str, name: &str, item: &Value, ignored: &mut Vec<String>) -> ThemeVariant {
    validate(item, name, ignored);
    let dark = item.get("mode").and_then(Value::as_str) == Some("dark");
    let get = |key: &str| item.get("colors")?.get(key)?.as_str().and_then(color);
    let fallback =
        |key: &str, light, dark_color| get(key).unwrap_or(if dark { dark_color } else { light });
    let surface = fallback("background", 0xffff_ffff, 0x0a0a_0aff);
    let sunken = fallback("muted.background", 0xf5f5_f5ff, 0x2626_26ff);
    let text = fallback("foreground", 0x0a0a_0aff, 0xfafa_faff);
    let border = fallback("border", 0xe5e5_e5ff, 0x2626_26ff);
    let accent = fallback("primary.background", 0x1717_17ff, 0xfafa_faff);
    let base = |key: &str| {
        get(key)
            .or_else(|| {
                named(
                    key.trim_start_matches("base."),
                    if dark { 400 } else { 600 },
                )
            })
            .unwrap_or(text)
    };
    let red = base("base.red");
    let yellow = base("base.yellow");
    Inputs {
        family,
        name,
        dark,
        square: item.get("radius").and_then(Value::as_u64) == Some(0),
        surface,
        sunken,
        text,
        border,
        accent,
        muted: get("muted.foreground").unwrap_or_else(|| blend(sunken, text, 0.7)),
        bar: get("title_bar.background").unwrap_or(surface),
        hairline: get("title_bar.border").unwrap_or(border),
        link: get("link.foreground")
            .or_else(|| get("link"))
            .unwrap_or(accent),
        on_accent: get("primary.foreground").unwrap_or(text),
        selection: get("list.active.background")
            .unwrap_or_else(|| (blend(surface, accent, 0.1) & 0xffff_ff00) | 0x33),
        secondary: fallback("secondary.background", 0xe5e5_e5ff, 0x2626_26ff),
        pressed: get("secondary.active.background"),
        red,
        yellow,
        warning: get("warning.background").unwrap_or(yellow),
        danger: get("danger.background").unwrap_or(red),
        green: base("base.green"),
        blue: base("base.blue"),
        cyan: base("base.cyan"),
    }
    .variant()
}

fn validate(item: &Value, name: &str, ignored: &mut Vec<String>) {
    let mut drop_value = |path: &str| ignored.push(format!("{name}: {path}"));
    let valid_color = |value: &Value| value.is_null() || value.as_str().and_then(color).is_some();
    for group in ["colors", "fonts", "highlight"] {
        let Some(properties) = item.get(group).and_then(Value::as_object) else {
            continue;
        };
        if group == "highlight"
            && let Some(syntax) = properties.get("syntax").and_then(Value::as_object)
        {
            for (key, value) in syntax {
                if !value.is_null()
                    && (!value.is_object()
                        || !value.get("color").is_none_or(valid_color)
                        || !value.get("font_style").is_none_or(|v| {
                            v.is_null()
                                || matches!(v.as_str(), Some("normal" | "italic" | "underline"))
                        })
                        || !value.get("font_weight").is_none_or(|v| {
                            v.is_null()
                                || v.as_u64().is_some_and(|n| {
                                    (100..=900).contains(&n) && n.is_multiple_of(100)
                                })
                        }))
                {
                    drop_value(&format!("highlight.syntax.{key}"));
                }
            }
        }
        for (key, value) in properties {
            let valid = match group {
                "fonts" => {
                    !matches!(key.as_str(), "interface" | "reading" | "headings" | "code")
                        || value.is_null()
                        || value.is_string()
                }
                "highlight" if key == "syntax" => true,
                _ => valid_color(value),
            };
            if !valid {
                drop_value(&format!("{group}.{key}"));
            }
        }
    }
    if let Some(object) = item.as_object() {
        for (key, value) in object {
            let valid = match key.as_str() {
                "radius" | "radius.lg" | "window.radius" => value.is_u64(),
                "font.size" | "mono_font.size" => value.is_number(),
                "font.family" | "mono_font.family" => value.is_string(),
                "shadow" | "is_default" => value.is_boolean(),
                _ => true,
            };
            if !valid && !value.is_null() {
                drop_value(key);
            }
        }
    }
}

fn color(text: &str) -> Option<u32> {
    if let Some(hex) = text.strip_prefix('#') {
        let hex = hex.trim_end();
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let full = match hex.len() {
            3 | 4 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 | 8 => hex.to_owned(),
            _ => return None,
        };
        let value = u32::from_str_radix(&full, 16).ok()?;
        return Some(if full.len() == 6 {
            (value << 8) | 255
        } else {
            value
        });
    }
    let (base, opacity) = text
        .split_once('/')
        .map_or((text, None), |(n, a)| (n, a.parse::<f32>().ok()));
    let (name, scale) = base
        .split_once('-')
        .map_or((base, 500), |(n, s)| (n, s.parse::<usize>().unwrap_or(500)));
    let value = named(&name.to_ascii_lowercase(), scale)?;
    let Some(percent) = opacity else {
        return Some(value);
    };
    if !percent.is_finite() || percent > 100. {
        return None;
    }
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let alpha = (percent.max(0.) / 100. * 255.).round() as u32;
    Some((value & 0xffff_ff00) | alpha)
}

#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn blend(from: u32, to: u32, weight: f32) -> u32 {
    let [red, green, blue, alpha] = from.to_be_bytes();
    let [tr, tg, tb, _] = to.to_be_bytes();
    let channel = |x: u8, y: u8| {
        let x = f32::from(x);
        (f32::from(y) - x).mul_add(weight, x).round_ties_even() as u8
    };
    u32::from_be_bytes([
        channel(red, tr),
        channel(green, tg),
        channel(blue, tb),
        alpha,
    ])
}
// Generated from gpui-component 1.0.0 try_parse_color, sampled at the eleven
// desktop scales. Color names and unusual scales use the desktop fallback.
fn named(name: &str, scale: usize) -> Option<u32> {
    if name == "white" {
        return Some(u32::MAX);
    }
    if name == "black" {
        return Some(255);
    }
    let i = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950]
        .iter()
        .position(|v| *v == scale)
        .unwrap_or(5);
    let (_, colors) = include_str!("scales.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(key, _)| *key == name)?;
    Some((u32::from_str_radix(colors.split_whitespace().nth(i)?, 16).ok()? << 8) | 255)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn danger_preserves_the_desktop_override_and_red_fallbacks() {
        let danger = |mode: &str, colors: Value| {
            let item = serde_json::json!({"mode": mode, "colors": colors});
            resolve("Example", "Custom", &item, &mut Vec::new())
                .colors
                .danger
        };
        assert_eq!(danger("light", serde_json::json!({})), 0xdc26_26ff);
        assert_eq!(danger("dark", serde_json::json!({})), 0xf871_71ff);
        let base = serde_json::json!({"base.red": "#fab"});
        let custom = serde_json::json!({"base.red": "#fab", "danger.background": "#12345680"});
        assert_eq!(danger("light", base), 0xffaa_bbff);
        assert_eq!(danger("dark", custom), 0x1234_5680);
    }

    #[test]
    fn search_highlight_uses_yellow_even_with_a_warning_override() {
        let item =
            serde_json::json!({"colors": {"base.yellow": "#fa0", "warning.background": "#fedcba"}});
        let colors = resolve("Example", "Light", &item, &mut Vec::new()).colors;
        assert_eq!(colors.highlight, 0xffaa_0059);
        assert_eq!(colors.warning, 0xfedc_baff);
    }

    #[test]
    fn warning_uses_the_desktop_background_override() {
        let warning = |colors: Value| {
            let item = serde_json::json!({"colors": colors});
            resolve("Example", "Light", &item, &mut Vec::new())
                .colors
                .warning
        };
        let base = serde_json::json!({"base.yellow": "#fa0"});
        let custom = serde_json::json!({"base.yellow": "#fa0", "warning.background": "#fedcba"});
        assert_eq!(warning(base), 0xffaa_00ff);
        assert_eq!(warning(custom), 0xfedc_baff);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn desktop_import_defaults() {
        for (mode, expected) in [
            (
                "light",
                [
                    0xffff_ffff,
                    0xf5f5_f5ff,
                    0x0a0a_0aff,
                    0x5050_50ff,
                    0xe5e5_e5ff,
                    0x1717_17ff,
                    0xe8e8_e833,
                    0xcece_ceff,
                ],
            ),
            (
                "dark",
                [
                    0x0a0a_0aff,
                    0x2626_26ff,
                    0xfafa_faff,
                    0xbaba_baff,
                    0x2626_26ff,
                    0xfafa_faff,
                    0x2222_2233,
                    0x1e1e_1eff,
                ],
            ),
        ] {
            let value = serde_json::json!({"name":"Example","themes":[{"mode":mode,"radius":-1,"fonts":{"code":3},"colors":{"primary.foreground":"oops","base.red":"red-500/60"},"highlight":{"syntax":{"comment":{"color":"oops"}}}}]});
            let (theme, _) = parse(value.to_string().as_bytes(), &[], false).unwrap();
            assert_eq!(
                theme.ignored,
                [
                    "Example: colors.primary.foreground",
                    "Example: fonts.code",
                    "Example: highlight.syntax.comment",
                    "Example: radius"
                ]
            );
            let c = theme.variants.first().unwrap().colors;
            assert_eq!(
                [
                    c.surface,
                    c.surface_sunken,
                    c.text,
                    c.text_muted,
                    c.border,
                    c.accent,
                    c.selection,
                    c.pressed
                ],
                expected
            );
            assert_eq!(c.text, c.text_on_accent);
            assert_eq!(c.text_link, c.accent);
            assert_eq!(c.surface, c.surface_bar);
            assert_eq!(c.border, c.hairline);
        }
        assert_eq!(color("red-500/60"), Some(0xef44_4499));
        assert_eq!(color("blue-500/60"), Some(0x3b82_f699));
    }
}
