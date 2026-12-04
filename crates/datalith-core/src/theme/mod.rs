//! Datalith theme families and the desktop loader's tolerant JSON normalization.
use anyhow::{Context as _, Result};
use serde_json::Value;

pub mod color;
pub mod document;
pub mod slots;

// From https://github.com/longbridge/gpui-component/tree/main/themes
pub const BUILT_INS: &[&str] = &[
    include_str!("../../../../assets/themes/datalith.json"),
    include_str!("../../../../assets/themes/asciinema.json"),
    include_str!("../../../../assets/themes/ayu.json"),
    include_str!("../../../../assets/themes/catppuccin.json"),
    include_str!("../../../../assets/themes/everforest.json"),
    include_str!("../../../../assets/themes/flexoki.json"),
    include_str!("../../../../assets/themes/gruvbox.json"),
    include_str!("../../../../assets/themes/hybrid.json"),
    include_str!("../../../../assets/themes/jellybeans.json"),
    include_str!("../../../../assets/themes/macos-classic.json"),
    include_str!("../../../../assets/themes/matrix.json"),
    include_str!("../../../../assets/themes/mellifluous.json"),
    include_str!("../../../../assets/themes/solarized.json"),
    include_str!("../../../../assets/themes/spaceduck.json"),
    include_str!("../../../../assets/themes/tokyonight.json"),
    include_str!("../../../../assets/themes/twilight.json"),
];

pub fn free_variant_name(family: &str, multi: bool, taken: impl Fn(&str) -> bool) -> String {
    let mut n = 1u64;
    loop {
        let candidate = if multi || n > 1 {
            format!("{family} Variant {n}")
        } else {
            family.to_owned()
        };
        if !taken(&candidate) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

#[must_use]
pub fn valid_variant_name(family: &str, variant: &str, multi: bool) -> bool {
    (!multi && variant == family)
        || variant
            .strip_prefix(family)
            .and_then(|tail| tail.strip_prefix(' '))
            .is_some_and(|suffix| !suffix.trim().is_empty())
}

/// Repair the family structure and drop individual invalid properties. Clients
/// supply their typed schema and color parser so the core stays independent of GPUI.
///
/// # Errors
/// Returns an error if a theme or variant cannot be represented as an object.
pub fn normalize(
    mut value: Value,
    valid_fragment: impl Fn(&str, Value) -> bool,
    valid_color: impl Fn(&Value) -> bool,
) -> Result<(Value, Vec<String>)> {
    if !value.is_object() {
        value = Value::Object(serde_json::Map::default());
    }
    let object = value
        .as_object_mut()
        .context("Theme file must contain an object")?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let name = if name.is_empty() {
        "Untitled theme"
    } else {
        name
    }
    .to_owned();
    object.insert("name".into(), name.clone().into());
    for field in ["author", "url"] {
        if object
            .get(field)
            .is_some_and(|v| !v.is_string() && !v.is_null())
        {
            object.remove(field);
        }
    }
    let themes = object
        .entry("themes")
        .or_insert_with(|| Value::Array(vec![]));
    if !themes.is_array() {
        *themes = Value::Array(vec![]);
    }
    let variants = themes
        .as_array_mut()
        .context("Theme variants must be an array")?;
    if variants.is_empty() {
        variants.push(serde_json::json!({
            "name": name,
            "mode": "light"
        }));
    }
    let multi = variants.len() > 1;
    let mut ignored = Vec::new();
    for (ix, variant) in variants.iter_mut().enumerate() {
        if !variant.is_object() {
            *variant = Value::Object(serde_json::Map::default());
        }
        let object = variant
            .as_object_mut()
            .context("Variant must be an object")?;
        let dark = object.get("mode").and_then(Value::as_str) == Some("dark");
        // Leave missing tokens unset in storage so runtime resolution can use
        // GPUI's mode-aware fallbacks. `resolved` fills effective values for presentation.
        let variant_name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if variant_name.is_empty() {
            object.insert(
                "name".into(),
                if multi {
                    format!("{name} Variant {}", ix.saturating_add(1))
                } else {
                    name.clone()
                }
                .into(),
            );
        } else {
            object.insert("name".into(), variant_name.into());
        }
        object.insert("mode".into(), if dark { "dark" } else { "light" }.into());
        let variant_name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        ignored.extend(
            sanitize_variant(object, &valid_fragment, &valid_color)
                .into_iter()
                .map(|path| format!("{variant_name}: {path}")),
        );
    }
    Ok((value, ignored))
}

/// Drop invalid values and return their paths within the variant.
fn sanitize_variant(
    variant: &mut serde_json::Map<String, Value>,
    valid_fragment: &impl Fn(&str, Value) -> bool,
    valid_color: &impl Fn(&Value) -> bool,
) -> Vec<String> {
    let mut ignored = Vec::new();
    // Validate each property in isolation: a bad font or one syntax color must
    // not hide the other tokens or prevent the family from loading.
    for group in ["colors", "fonts", "highlight"] {
        let Some(mut properties) = variant
            .remove(group)
            .and_then(|value| value.as_object().cloned())
        else {
            continue;
        };
        if group == "highlight" {
            if let Some(mut syntax) = properties
                .remove("syntax")
                .and_then(|v| v.as_object().cloned())
            {
                syntax.retain(|key, value| {
                    let mut inner = serde_json::Map::new();
                    inner.insert(key.clone(), value.clone());
                    let mut highlight = serde_json::Map::new();
                    highlight.insert("syntax".into(), Value::Object(inner));
                    let valid = valid_fragment("highlight", Value::Object(highlight))
                        && value.get("color").is_none_or(valid_color);
                    if !valid {
                        ignored.push(format!("highlight.syntax.{key}"));
                    }
                    valid
                });
                properties.insert("syntax".into(), Value::Object(syntax));
            }
            properties
                .entry("syntax")
                .or_insert_with(|| Value::Object(serde_json::Map::default()));
        }
        properties.retain(|key, value| {
            let mut one = serde_json::Map::new();
            one.insert(key.clone(), value.clone());
            let valid = valid_fragment(group, Value::Object(one))
                && (group == "fonts" || (key == "syntax" || valid_color(value)));
            if !valid {
                ignored.push(format!("{group}.{key}"));
            }
            valid
        });
        variant.insert(group.into(), Value::Object(properties));
    }
    variant.retain(|key, value| {
        let valid = ["name", "mode", "colors", "fonts", "highlight"].contains(&key.as_str())
            || valid_fragment(key, value.clone());
        if !valid {
            ignored.push(key.clone());
        }
        valid
    });
    ignored
}
