//! Shared by the `parity_*` tests: the golden comparison of `datalith-parity` (architecture §7.2,
//! step 3). The view models these tests check are the core's own.

#![allow(dead_code, reason = "each parity test binary uses part of the support")]

use serde_json::Value;

/// A golden of `fixtures/parity/golden`, parsed.
///
/// # Panics
/// Panics when the golden is not JSON.
#[must_use]
pub fn golden(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("unreadable golden: {error}"))
}

/// How far two numbers may drift apart: `datalith_parity::golden::Tolerance`.
#[derive(Clone, Copy)]
pub struct Tolerance {
    pub absolute: f64,
    pub relative: f64,
}

pub const TIGHT: Tolerance = Tolerance {
    absolute: 1e-5,
    relative: 1e-5,
};

/// `datalith_parity::golden::Tolerance::LAYOUT`.
pub const LAYOUT: Tolerance = Tolerance {
    absolute: 0.05,
    relative: 0.0,
};

/// Fails with the first difference between the golden and the value the app builds.
///
/// # Panics
/// Panics when the values differ.
pub fn assert_matches(name: &str, expected: &Value, actual: &Value, tolerance: Tolerance) {
    if let Err(difference) = compare(expected, actual, tolerance, "$") {
        panic!("{name}: the app differs from the desktop golden\n{difference}");
    }
}

fn compare(expected: &Value, actual: &Value, tolerance: Tolerance, at: &str) -> Result<(), String> {
    match (expected, actual) {
        (Value::Number(e), Value::Number(a)) => {
            let (Some(e), Some(a)) = (e.as_f64(), a.as_f64()) else {
                return Err(format!("{at}: unreadable number"));
            };
            let bound = e.abs().max(a.abs());
            if (e - a).abs() <= tolerance.relative.mul_add(bound, tolerance.absolute) {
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
            let mut expected_keys: Vec<_> = e.keys().collect();
            let mut actual_keys: Vec<_> = a.keys().collect();
            expected_keys.sort();
            actual_keys.sort();
            if expected_keys != actual_keys {
                return Err(format!(
                    "{at}: expected keys {expected_keys:?}, got {actual_keys:?}"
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

/// An `f32` as the goldens write it: `datalith_parity::golden::number`.
#[must_use]
pub fn number(value: f32) -> Value {
    format!("{value}")
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number)
}
