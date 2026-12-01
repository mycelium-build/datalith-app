//! GPUI-free port of the desktop theme loader in `app/themes/storage.rs`,
//! font normalization in `document.rs` and import naming in `library/persistence.rs`.
//! Project the presentation fields used on iOS.
mod colors;

use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, uniffi::Record)]
pub struct ParsedThemeFamily {
    pub name: String,
    pub variants: Vec<ParsedThemeVariant>,
}

#[derive(Debug, uniffi::Record)]
pub struct ParsedThemeVariant {
    pub name: String,
    pub dark: bool,
    pub colors: HashMap<String, u32>,
    pub fonts: HashMap<String, String>,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ThemeImportError {
    #[error("{message}")]
    Invalid { message: String },
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn fonts(value: &Value) -> HashMap<String, String> {
    let roles = value.get("fonts").unwrap_or(&Value::Null);
    ["interface", "reading", "headings", "code"]
        .into_iter()
        .filter_map(|role| {
            let font = text(roles, role).or_else(|| match role {
                "interface" => text(value, "font.family"),
                "code" => text(value, "mono_font.family"),
                _ => None,
            })?;
            Some((role.to_owned(), font.to_owned()))
        })
        .collect()
}

fn pigments(value: &Value) -> HashMap<String, u32> {
    let mut result = HashMap::new();
    for (key, raw) in value
        .get("colors")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if let Some(color) = raw.as_str().and_then(colors::parse) {
            result.insert(key.clone(), color);
        }
    }
    let highlight = value.get("highlight").unwrap_or(&Value::Null);
    for (key, raw) in highlight.as_object().into_iter().flatten() {
        if let Some(color) = raw.as_str().and_then(colors::hex) {
            result.insert(format!("highlight:{key}"), color);
        }
    }
    for (key, style) in highlight
        .get("syntax")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if style.get("font_style").is_some_and(|v| {
            !v.is_null() && !matches!(v.as_str(), Some("normal" | "italic" | "underline"))
        }) || style.get("font_weight").is_some_and(|v| {
            !v.is_null()
                && !matches!(
                    v.as_u64(),
                    Some(100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900)
                )
        }) {
            continue;
        }
        if let Some(color) = style
            .get("color")
            .and_then(Value::as_str)
            .and_then(colors::hex)
        {
            result.insert(format!("highlight:syntax.{key}"), color);
        }
    }
    result
}

fn copy_name(original: &str, families: &[String]) -> String {
    let taken = |name: &str| families.iter().any(|f| f.eq_ignore_ascii_case(name));
    if !taken(original) {
        return original.to_owned();
    }
    let mut candidate = format!("{original} - Copy");
    let mut n = 2_u64;
    while taken(&candidate) {
        candidate = format!("{original} - Copy {n}");
        n = n.saturating_add(1);
    }
    candidate
}

fn free_name(name: &str, multi: bool, used: &HashSet<String>) -> String {
    let mut n = 1_u64;
    loop {
        let candidate = if multi || n > 1 {
            format!("{name} Variant {n}")
        } else {
            name.to_owned()
        };
        if !used.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

/// Read the same UTF-8 JSON accepted by desktop import. Verify submitted
/// variant names before repairing their prefixes, as desktop does.
///
/// # Errors
/// Returns an error for invalid JSON or a duplicate submitted variant name.
#[uniffi::export]
pub fn parse_theme_family(
    data: &[u8],
    families: &[String],
    variants: &[String],
) -> Result<ParsedThemeFamily, ThemeImportError> {
    let document: Value =
        serde_json::from_slice(data).map_err(|error| ThemeImportError::Invalid {
            message: error.to_string(),
        })?;
    let original = text(&document, "name").unwrap_or("Untitled theme");
    let name = copy_name(original, families);
    let entries = document
        .get("themes")
        .and_then(Value::as_array)
        .filter(|v| !v.is_empty())
        .map_or(&[Value::Null][..], Vec::as_slice);
    let multi = entries.len() > 1;
    let mut used: HashSet<_> = variants.iter().map(|v| v.to_ascii_lowercase()).collect();
    let mut submitted = used.clone();
    let mut parsed = Vec::new();
    for (ix, entry) in entries.iter().enumerate() {
        let mut title = text(entry, "name").map_or_else(
            || {
                if multi {
                    format!("{original} Variant {}", ix.saturating_add(1))
                } else {
                    original.to_owned()
                }
            },
            str::to_owned,
        );
        if original != name {
            title = format!("{name}{}", title.strip_prefix(original).unwrap_or(&title));
        }
        if !submitted.insert(title.to_ascii_lowercase()) {
            return Err(ThemeImportError::Invalid {
                message: format!("A theme variant named “{title}” already exists."),
            });
        }
        let valid = (!multi && title == name)
            || title
                .strip_prefix(&name)
                .and_then(|s| s.strip_prefix(' '))
                .is_some_and(|s| !s.trim().is_empty());
        if !valid || used.contains(&title.to_ascii_lowercase()) {
            title = free_name(&name, multi, &used);
        }
        used.insert(title.to_ascii_lowercase());
        parsed.push(ParsedThemeVariant {
            name: title,
            dark: entry.get("mode").and_then(Value::as_str) == Some("dark"),
            colors: pigments(entry),
            fonts: fonts(entry),
        });
    }
    Ok(ParsedThemeFamily {
        name,
        variants: parsed,
    })
}

#[cfg(test)]
mod tests;
