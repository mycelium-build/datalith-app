//! Ported from `crates/datalith-ui/src/viewers/base/cells.rs`.
/// Splits `[[target|label]]`-shaped string values into interactive parts.
// Source: crates/datalith-ui/src/viewers/base/cells.rs
pub(super) fn wikilink_parts(value: &serde_json::Value) -> Option<(String, String)> {
    let raw = value.as_str()?;
    let inner = raw.strip_prefix("[[")?.strip_suffix("]]")?;
    let (target, label) = inner.split_once('|').unwrap_or((inner, inner));
    Some((label.to_string(), target.to_string()))
}

/// Renders a scalar the way the compatibility matrix documents: lists as
/// comma-separated values, objects as compact YAML, nulls as empty cells.
// Source: crates/datalith-ui/src/viewers/base/cells.rs
pub(super) fn format_scalar_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(number) => format_number_text(number),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(values) => values
            .iter()
            .map(format_scalar_text)
            .collect::<Vec<_>>()
            .join(", "),
        serde_json::Value::Object(_) => yaml_serde::to_string(value)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

// Source: crates/datalith-ui/src/viewers/base/cells.rs
fn format_number_text(number: &serde_json::Number) -> String {
    number
        .as_i64()
        .map(|value| value.to_string())
        .or_else(|| {
            number.as_f64().map(|value| {
                let rounded = (value * 1000.0).round() / 1000.0;
                if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
                    format!("{rounded:.0}")
                } else {
                    format!("{rounded}")
                }
            })
        })
        .unwrap_or_default()
}

// Source: crates/datalith-ui/src/viewers/base/mod.rs
pub(super) fn edited_value(
    original: Option<&serde_json::Value>,
    text: &str,
) -> anyhow::Result<Option<serde_json::Value>> {
    use serde_json::Value;
    if text.is_empty() {
        return Ok(None);
    }
    let value = match original {
        Some(Value::Number(_)) => Value::Number(
            text.trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Enter a valid number"))?,
        ),
        Some(Value::Bool(_)) => Value::Bool(
            text.trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Enter true or false"))?,
        ),
        Some(Value::Array(_) | Value::Object(_)) => {
            anyhow::bail!("This property requires a structured value")
        }
        _ => Value::String(text.to_owned()),
    };
    Ok(Some(value))
}
