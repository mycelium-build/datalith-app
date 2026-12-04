//! A theme file read without GPUI.
//!
//! The family, its variants with their colours and fonts, the names an import takes. The desktop's loader (`app/themes/storage.rs`, `library/persistence.rs`)
//! reads the same files with gpui-component's typed schema; this reads them with the same rules
//! (`normalize`, `free_variant_name`, `slots::copy_name`) for Datalith Native.

use std::collections::{BTreeMap, HashSet};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

use super::slots::{FontRole, FontSettings, ThemeKind, copy_name};
use super::{BUILT_INS, color, free_variant_name, normalize, valid_variant_name};

/// A theme family as read from its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFamilyDoc {
    pub name: String,
    pub variants: Vec<ThemeVariantDoc>,
    /// The normalized file with its final family and variant names, as an import is kept.
    pub source: String,
}

/// One variant of a family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeVariantDoc {
    pub name: String,
    pub kind: ThemeKind,
    /// The colours the file sets, by their key in the file (`muted.background`), as written.
    pub colors: BTreeMap<String, String>,
    /// The families the variant sets per role, the legacy `font.family` and `mono_font.family`
    /// included.
    pub fonts: FontSettings,
}

impl ThemeVariantDoc {
    /// The colour tokens, resolved as gpui-component does (`color::resolve`).
    #[must_use]
    pub fn resolved(&self) -> BTreeMap<&'static str, color::Rgba> {
        color::resolve(&self.colors, self.kind.is_dark())
    }
}

fn valid_syntax(style: &Value) -> bool {
    if style.is_null() {
        return true;
    }
    style.is_object()
        && (at(style, "color").is_null()
            || at(style, "color")
                .as_str()
                .is_some_and(|s| s.starts_with('#') && color::parse(s).is_some()))
        && (at(style, "font_style").is_null()
            || matches!(
                at(style, "font_style").as_str(),
                Some("normal" | "italic" | "underline")
            ))
        && (at(style, "font_weight").is_null()
            || at(style, "font_weight")
                .as_u64()
                .is_some_and(|w| (100..=900).contains(&w) && w % 100 == 0))
}

/// The fragments gpui-component's `ThemeConfig` and Datalith's `FontSettings` accept. Unknown
/// variant fields are tolerated.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the signature `normalize` takes, shared with the desktop"
)]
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
                            .is_some_and(|s| s.starts_with('#') && color::parse(s).is_some())
                }
            })
        }),
        _ => true,
    }
}

/// A field of an object, `Null` when missing.
fn at<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

/// Sets a field of an object; anything else is left as it is.
fn set(value: &mut Value, key: &str, field: impl Into<Value>) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.to_owned(), field.into());
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn variant(doc: &Value, name: String) -> ThemeVariantDoc {
    let colors = at(doc, "colors")
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect();
    let mut fonts = FontSettings::default();
    for role in FontRole::ALL {
        fonts.set_family(
            role,
            text(at(at(doc, "fonts"), role.key())).map(str::to_owned),
        );
    }
    let fonts_with_legacy = {
        let mut all = FontSettings::default();
        for role in FontRole::ALL {
            all.set_family(
                role,
                fonts
                    .role(
                        role,
                        text(at(doc, "font.family")),
                        text(at(doc, "mono_font.family")),
                    )
                    .map(str::to_owned),
            );
        }
        all
    };
    ThemeVariantDoc {
        name,
        kind: ThemeKind::from_dark(at(doc, "mode") == "dark"),
        colors,
        fonts: fonts_with_legacy,
    }
}

/// Reads a theme file. `families` and `variants` are the names already taken: a taken family name
/// becomes "<name> - Copy", a taken or invalid variant name a free one, as the desktop imports.
///
/// # Errors
/// Invalid JSON, an import without a `themes` array, or two submitted variants of the same name.
pub fn read(
    text: &str,
    families: &[String],
    variants: &[String],
    imported: bool,
) -> Result<ThemeFamilyDoc> {
    let value: Value = serde_json::from_str(text)?;
    if imported {
        ensure!(
            value.get("themes").is_some_and(Value::is_array),
            "Missing theme variants"
        );
    }
    let (mut value, _) = normalize(value, valid_fragment, |v| {
        v.as_str().is_none_or(|s| color::parse(s).is_some())
    })?;
    let original = at(&value, "name")
        .as_str()
        .context("Missing theme name")?
        .to_owned();
    let taken_family = |name: &str| families.iter().any(|f| f.eq_ignore_ascii_case(name));
    let name = if taken_family(&original) {
        copy_name(&original, taken_family)
    } else {
        original.clone()
    };
    set(&mut value, "name", name.clone());
    let docs = value
        .get_mut("themes")
        .and_then(Value::as_array_mut)
        .context("Missing variants")?;
    let multi = docs.len() > 1;
    let mut taken: HashSet<_> = variants.iter().map(|n| n.to_ascii_lowercase()).collect();
    // The desktop checks import collisions before repairing variant prefixes.
    for doc in &mut *docs {
        let old = at(doc, "name").as_str().context("Missing variant name")?;
        let new = if name == original {
            old.to_owned()
        } else {
            format!("{name}{}", old.strip_prefix(&original).unwrap_or(old))
        };
        ensure!(
            taken.insert(new.to_ascii_lowercase()),
            "A theme variant named “{new}” already exists."
        );
        set(doc, "name", new);
    }
    let mut taken: HashSet<_> = variants.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut result = Vec::new();
    for doc in docs {
        let mut label = at(doc, "name")
            .as_str()
            .context("Missing variant name")?
            .to_owned();
        if !valid_variant_name(&name, &label, multi) || taken.contains(&label.to_ascii_lowercase())
        {
            label = free_variant_name(&name, multi, |n| taken.contains(&n.to_ascii_lowercase()));
        }
        set(doc, "name", label.clone());
        taken.insert(label.to_ascii_lowercase());
        result.push(variant(doc, label));
    }
    Ok(ThemeFamilyDoc {
        name,
        variants: result,
        source: value.to_string(),
    })
}

/// The built-in families, Datalith first.
#[must_use]
pub fn built_ins() -> Vec<ThemeFamilyDoc> {
    BUILT_INS
        .iter()
        .filter_map(|text| read(text, &[], &[], false).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_built_ins_and_imports_like_the_desktop() {
        let all = built_ins();
        assert_eq!(all.len(), BUILT_INS.len());
        assert_eq!(all[0].name, "Datalith");
        let original = &all[0];
        let copy = read(
            BUILT_INS[0],
            std::slice::from_ref(&original.name),
            &original
                .variants
                .iter()
                .map(|v| v.name.clone())
                .collect::<Vec<_>>(),
            true,
        )
        .unwrap();
        assert_eq!(copy.name, "Datalith - Copy");
        assert_eq!(copy.variants[1].name, "Datalith - Copy Dark");
        assert_eq!(read(&copy.source, &[], &[], true).unwrap().name, copy.name);
        for bad in [
            "{",
            "{}",
            "[]",
            r#"{"themes":[{"name":"Same"},{"name":"same"}]}"#,
        ] {
            assert!(read(bad, &[], &[], true).is_err(), "{bad}");
        }
        let repaired = read(
            r##"{"themes":[{"colors":{"primary.background":"#1234","border":"invalid"},"font.family":"Inter"}]}"##,
            &[],
            &[],
            true,
        )
        .unwrap();
        let variant = &repaired.variants[0];
        assert_eq!(variant.resolved()["primary"].to_u32(), 0x1122_3344);
        assert_eq!(
            variant.resolved()["border"],
            color::parse("neutral-200").unwrap()
        );
        assert_eq!(variant.fonts.family(FontRole::Interface), Some("Inter"));
    }
}
