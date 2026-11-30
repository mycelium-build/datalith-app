//! Portable projection of the desktop theme document. Named colors are the sRGB
//! values of gpui-component 0.9.1's default-colors.json (hslChannel).
use crate::{FfiError, Result};
use anyhow::{Context, ensure};
use datalith_core::theme::{self, BUILT_INS};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

#[derive(uniffi::Record)]
pub struct ThemeVariant {
    pub name: String,
    pub dark: bool,
    /// Android ARGB, including alpha (desktop JSON uses trailing alpha).
    pub colors: HashMap<String, i32>,
    pub fonts: HashMap<String, String>,
}

#[derive(uniffi::Record)]
pub struct ThemeFamily {
    pub name: String,
    pub variants: Vec<ThemeVariant>,
    /// Canonical import, with its permanent family and variant names.
    pub source: String,
}

static NAMED: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("named-colors.json")).expect("embedded GPUI color scales")
});

fn argb(text: &str) -> Option<i32> {
    let (hex, opacity) = if let Some(hex) = text.strip_prefix('#') {
        (hex.trim_end().to_owned(), None)
    } else {
        let (color, opacity) = text
            .split_once('/')
            .map_or((text, None), |(c, a)| (c, a.parse::<f32>().ok()));
        if opacity.is_some_and(|a| a > 100.) {
            return None;
        }
        let (name, scale) = color.split_once('-').unwrap_or((color, "500"));
        let name = name.to_ascii_lowercase();
        let base = NAMED
            .get(&name)
            .or_else(|| NAMED.get(&format!("{name}-{scale}")))
            .or_else(|| NAMED.get(&format!("{name}-500")))?;
        (base.clone(), opacity)
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let expanded = match hex.len() {
        3 | 4 => hex.chars().flat_map(|ch| [ch, ch]).collect(),
        6 | 8 => hex,
        _ => return None,
    };
    let value = u32::from_str_radix(&expanded, 16).ok()?;
    let packed = if expanded.len() == 8 {
        value.rotate_right(8)
    } else {
        let a = (opacity.unwrap_or(100.).clamp(0., 100.) * 2.55).round() as u32;
        (a << 24) | value
    };
    Some(packed as i32)
}

/// The solid tokens used by the mobile UI, in the same dependency order as
/// ThemeColor::apply_config. Only primitive defaults come from GPUI's mode palette.
fn resolve_colors(colors: &mut HashMap<String, i32>, dark: bool) {
    for (key, light, night) in [
        ("background", "white", "neutral-950"),
        ("foreground", "neutral-950", "neutral-50"),
        ("border", "neutral-200", "neutral-800"),
        ("muted.background", "neutral-100", "neutral-800"),
        ("primary.background", "neutral-900", "neutral-50"),
        ("secondary.background", "neutral-200", "neutral-800"),
        ("base.red", "red-600", "red-400"),
        ("base.green", "green-600", "green-400"),
        ("base.yellow", "yellow-600", "yellow-400"),
        ("base.cyan", "cyan-600", "cyan-400"),
    ] {
        colors
            .entry(key.into())
            .or_insert_with(|| argb(if dark { night } else { light }).expect("GPUI primitive"));
    }
    for (key, fallback) in [
        ("success.background", "base.green"),
        ("warning.background", "base.yellow"),
        ("danger.background", "base.red"),
        ("info.background", "base.cyan"),
        ("link", "primary.background"),
        ("primary.foreground", "foreground"),
        ("accent.background", "secondary.background"),
        ("sidebar.accent.background", "accent.background"),
        ("sidebar.border", "border"),
        ("title_bar.background", "background"),
        ("title_bar.border", "border"),
    ] {
        let color = colors[fallback];
        colors.entry(key.into()).or_insert(color);
    }
    for (key, bg, fg, opacity) in [
        ("sidebar.background", "background", "border", 0.15),
        ("muted.foreground", "muted.background", "foreground", 0.7),
    ] {
        let base = colors[bg].to_be_bytes();
        let top = colors[fg].to_be_bytes();
        let mut result = base;
        let alpha = f32::from(top[0]) / 255. * opacity;
        for i in 1..4 {
            result[i] =
                (f32::from(base[i]) * (1. - alpha) + f32::from(top[i]) * alpha).round() as u8;
        }
        colors
            .entry(key.into())
            .or_insert(i32::from_be_bytes(result));
    }
}

fn valid_syntax(style: &Value) -> bool {
    if style.is_null() {
        return true;
    }
    style.is_object()
        && (style["color"].is_null()
            || style["color"]
                .as_str()
                .is_some_and(|s| s.starts_with('#') && argb(s).is_some()))
        && (style["font_style"].is_null()
            || matches!(
                style["font_style"].as_str(),
                Some("normal" | "italic" | "underline")
            ))
        && (style["font_weight"].is_null()
            || style["font_weight"]
                .as_u64()
                .is_some_and(|w| (100..=900).contains(&w) && w % 100 == 0))
}

/// Validate isolated fragments in the wire format consumed by GPUI's
/// ThemeConfig and Datalith's FontSettings. Unknown variant fields are tolerated.
fn valid_fragment(key: &str, value: Value) -> bool {
    if value.is_null() {
        return key != "is_default";
    }
    match key {
        "is_default" | "shadow" => value.is_boolean(),
        "font.size" | "mono_font.size" => value.is_number(),
        "font.family" | "mono_font.family" => value.is_string(),
        "radius" | "radius.lg" | "window.radius" => value.is_u64(),
        "colors" | "fonts" => value
            .as_object()
            .is_some_and(|map| map.values().all(|v| v.is_string() || v.is_null())),
        "highlight" => value.as_object().is_some_and(|map| {
            map.iter().all(|(k, v)| {
                if k == "syntax" {
                    v.as_object()
                        .is_some_and(|syntax| syntax.values().all(valid_syntax))
                } else {
                    v.is_null()
                        || v.as_str()
                            .is_some_and(|s| s.starts_with('#') && argb(s).is_some())
                }
            })
        }),
        _ => true,
    }
}

fn variant_record(doc: &Value, name: String) -> ThemeVariant {
    let dark = doc["mode"] == "dark";
    let mut colors: HashMap<_, _> = doc["colors"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), argb(v.as_str()?)?)))
        .collect();
    for (key, value) in doc["highlight"].as_object().into_iter().flatten() {
        if key == "syntax" {
            for (name, style) in value.as_object().into_iter().flatten() {
                if let Some(color) = style["color"].as_str().and_then(argb) {
                    colors.insert(format!("highlight:syntax.{name}"), color);
                }
            }
        } else if let Some(color) = value.as_str().and_then(argb) {
            colors.insert(format!("highlight:{key}"), color);
        }
    }
    resolve_colors(&mut colors, dark);
    let mut fonts = HashMap::new();
    for (role, legacy) in [
        ("interface", Some("font.family")),
        ("reading", None),
        ("headings", None),
        ("code", Some("mono_font.family")),
    ] {
        let explicit = doc["fonts"][role]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(family) = explicit.or_else(|| {
            legacy
                .and_then(|key| doc[key].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        }) {
            fonts.insert(role.to_owned(), family.to_owned());
        }
    }
    ThemeVariant {
        name,
        dark,
        colors,
        fonts,
    }
}

fn load(
    text: &str,
    families: &[String],
    variants: &[String],
    imported: bool,
) -> anyhow::Result<ThemeFamily> {
    let value: Value = serde_json::from_str(text)?;
    if imported {
        ensure!(
            value.get("themes").is_some_and(Value::is_array),
            "Missing theme variants"
        );
    }
    let (mut value, _) = theme::normalize(value, valid_fragment, |v| {
        v.as_str().is_none_or(|s| argb(s).is_some())
    })?;
    let original = value["name"]
        .as_str()
        .context("Missing theme name")?
        .to_owned();
    let mut name = original.clone();
    if families.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
        name = format!("{original} - Copy");
        let mut i = 2;
        while families.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            name = format!("{original} - Copy {i}");
            i += 1;
        }
    }
    value["name"] = name.clone().into();
    let docs = value["themes"].as_array_mut().context("Missing variants")?;
    let multi = docs.len() > 1;
    let mut taken: HashSet<_> = variants.iter().map(|n| n.to_ascii_lowercase()).collect();
    // Desktop checks import collisions before repairing variant prefixes.
    for doc in &mut *docs {
        let old = doc["name"].as_str().context("Missing variant name")?;
        let new = if name == original {
            old.to_owned()
        } else {
            format!("{name}{}", old.strip_prefix(&original).unwrap_or(old))
        };
        ensure!(
            taken.insert(new.to_ascii_lowercase()),
            "Duplicate variant name"
        );
        doc["name"] = new.into();
    }
    let mut taken: HashSet<_> = variants.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut result = Vec::new();
    for doc in docs {
        let mut label = doc["name"]
            .as_str()
            .context("Missing variant name")?
            .to_owned();
        if !theme::valid_variant_name(&name, &label, multi)
            || taken.contains(&label.to_ascii_lowercase())
        {
            label =
                theme::free_variant_name(&name, multi, |n| taken.contains(&n.to_ascii_lowercase()));
        }
        doc["name"] = label.clone().into();
        taken.insert(label.to_ascii_lowercase());
        result.push(variant_record(doc, label));
    }
    Ok(ThemeFamily {
        name,
        variants: result,
        source: if imported {
            value.to_string()
        } else {
            String::new()
        },
    })
}

#[uniffi::export]
pub fn built_in_themes() -> Result<Vec<ThemeFamily>> {
    BUILT_INS
        .iter()
        .map(|s| load(s, &[], &[], false).map_err(FfiError::from_error))
        .collect()
}

#[uniffi::export]
pub fn import_theme(
    source: String,
    families: Vec<String>,
    variants: Vec<String>,
) -> Result<ThemeFamily> {
    load(&source, &families, &variants, true).map_err(FfiError::from_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_imports() {
        let all = built_in_themes().unwrap();
        assert_eq!(all.len(), 16);
        assert!(all.iter().all(|f| !f.variants.is_empty()));
        for family in &all {
            for variant in &family.variants {
                assert!(
                    variant.colors.contains_key("background"),
                    "{}",
                    variant.name
                );
            }
        }
        let original = &all[0];
        let copy = import_theme(
            BUILT_INS[0].into(),
            vec![original.name.clone()],
            original.variants.iter().map(|v| v.name.clone()).collect(),
        )
        .unwrap();
        assert_eq!(copy.name, "Datalith - Copy");
        assert_eq!(copy.variants[1].name, "Datalith - Copy Dark");
        assert_eq!(load(&copy.source, &[], &[], true).unwrap().name, copy.name);
        for bad in [
            "{",
            "{}",
            "[]",
            r#"{"themes":[{"name":"Same"},{"name":"same"}]}"#,
        ] {
            assert!(load(bad, &[], &[], true).is_err());
        }
    }
    #[test]
    fn repairs_bad_tokens_and_preserves_rgba() {
        let f = load(r##"{"themes":[{"colors":{"primary.background":"#1234","link":"red-500/50","border":"invalid"}}]}"##,&[],&[],true).unwrap();
        let c = &f.variants[0].colors;
        assert_eq!(c["primary.background"], 0x44112233);
        assert_eq!((c["link"] as u32) >> 24, 128);
        assert_eq!(c["border"], argb("neutral-200").unwrap());
    }
}
