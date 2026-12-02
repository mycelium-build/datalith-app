//! Committed goldens: compare by default, rewrite with `UPDATE_GOLDEN=1`.

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use serde_json::Value;

/// How far two numbers of a golden may drift apart.
///
/// Values are computed with `f32` and the platform's `libm` (`sin`, `cos`, `hypot`). On one
/// machine the desktop and the app compute them bit for bit alike.
#[derive(Clone, Copy, Debug)]
pub struct Tolerance {
    pub absolute: f64,
    pub relative: f64,
}

impl Tolerance {
    /// For values computed in a few operations: scores, radii, colours.
    pub const TIGHT: Self = Self {
        absolute: 1e-5,
        relative: 1e-5,
    };
    /// For positions after hundreds of simulation steps, in world units: 0.05, whatever the
    /// coordinate.
    ///
    /// No tolerance can absorb a `libm` that rounds differently: the simulation is chaotic, and
    /// moving every start position by one ulp moves nodes of the Wiki graph by up to 4.5 units
    /// after 300 steps (Network: 0.2), measured on macOS. A golden that fails only on another
    /// platform means that platform's `libm` differs; the layout golden then has to be checked
    /// on the platform that runs CI.
    pub const LAYOUT: Self = Self {
        absolute: 0.05,
        relative: 0.0,
    };

    fn accepts(self, expected: f64, actual: f64) -> bool {
        let bound = expected.abs().max(actual.abs());
        (expected - actual).abs() <= self.relative.mul_add(bound, self.absolute)
    }
}

/// `fixtures/parity/golden/<name>.json`.
#[must_use]
pub fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/parity/golden")
        .join(format!("{name}.json"))
}

/// Whether this run rewrites the goldens.
///
/// # Errors
/// Refuses `UPDATE_GOLDEN=1` when `CI` is set: CI checks the committed goldens, it never writes
/// them.
pub fn updating() -> Result<bool> {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some_and(|value| value == "1");
    if update && std::env::var_os("CI").is_some() {
        bail!("UPDATE_GOLDEN=1 is refused when CI is set: regenerate the goldens locally");
    }
    Ok(update)
}

/// Compares `actual` with the golden `name`, or rewrites the golden under `UPDATE_GOLDEN=1`.
///
/// # Errors
/// Returns the first difference, or an error reading or writing the golden.
pub fn check(name: &str, actual: &Value, tolerance: Tolerance) -> Result<()> {
    let path = path(name);
    if updating()? {
        let mut text = serde_json::to_string_pretty(&canonical(actual))?;
        text.push('\n');
        std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
        return Ok(());
    }
    let text = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "read {}; run UPDATE_GOLDEN=1 cargo test -p datalith-parity to create it",
            path.display()
        )
    })?;
    let expected: Value = serde_json::from_str(&text)?;
    if let Err(difference) = compare(&expected, actual, tolerance, "$") {
        bail!(
            "{name}: the desktop value differs from {}\n{difference}\n\
             If the desktop change is intended, run UPDATE_GOLDEN=1 cargo test -p datalith-parity \
             and name that change in the commit.",
            path.display()
        );
    }
    Ok(())
}

/// `value` with the keys of every object in sorted order.
///
/// `serde_json` keeps insertion order when
/// another crate of the build enables its `preserve_order` feature, so without this the same value
/// would print differently in a workspace build and in a build of this crate alone.
#[must_use]
pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(object) => {
            let mut entries: Vec<_> = object.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key.clone(), canonical(value)))
                    .collect(),
            )
        }
        _ => value.clone(),
    }
}

/// The first difference between two JSON values, numbers within `tolerance`.
///
/// # Errors
/// Returns where the values differ and how.
pub fn compare(
    expected: &Value,
    actual: &Value,
    tolerance: Tolerance,
    at: &str,
) -> Result<(), String> {
    match (expected, actual) {
        (Value::Number(e), Value::Number(a)) => {
            let (Some(e), Some(a)) = (e.as_f64(), a.as_f64()) else {
                return Err(format!("{at}: unreadable number"));
            };
            if tolerance.accepts(e, a) {
                Ok(())
            } else {
                Err(format!("{at}: expected {e}, got {a}"))
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            if e.len() != a.len() {
                return Err(format!(
                    "{at}: expected {} items, got {}\nexpected: {expected}\ngot: {actual}",
                    e.len(),
                    a.len()
                ));
            }
            e.iter()
                .zip(a)
                .enumerate()
                .try_for_each(|(i, (e, a))| compare(e, a, tolerance, &format!("{at}[{i}]")))
        }
        (Value::Object(e), Value::Object(a)) => {
            let keys = |object: &serde_json::Map<String, Value>| {
                let mut keys = object.keys().cloned().collect::<Vec<_>>();
                keys.sort();
                keys
            };
            if keys(e) != keys(a) {
                return Err(format!(
                    "{at}: expected keys {:?}, got {:?}",
                    keys(e),
                    keys(a)
                ));
            }
            e.iter().try_for_each(|(key, e)| {
                a.get(key).map_or_else(
                    || Err(format!("{at}.{key}: missing")),
                    |a| compare(e, a, tolerance, &format!("{at}.{key}")),
                )
            })
        }
        _ if expected == actual => Ok(()),
        _ => Err(format!("{at}: expected {expected}, got {actual}")),
    }
}

/// An `f32` as the shortest decimal that reads back as the same `f32`.
#[must_use]
pub fn number(value: f32) -> Value {
    format!("{value}")
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number)
}
