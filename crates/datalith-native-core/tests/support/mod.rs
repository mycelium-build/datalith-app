//! Shared by the `parity_*` tests: the parity fixture vault opened through the old Android FFI
//! crate, and the golden comparison of `datalith-parity` (architecture §7.2, step 3).
//!
//! Until the legacy bridge of F4 and the slices that move each screen into this crate, the view
//! models these tests check are the old Android crate's. S4C, S6C and S7C point them at the
//! core's own view models.

#![allow(dead_code, reason = "each parity test binary uses part of the support")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use datalith_android_ffi::{DocumentProvider, FfiError, Metadata, Vault};
use datalith_vault::source;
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

/// A folder served through the Android document-provider callbacks, as the app's SAF grant is.
struct Folder(PathBuf);

fn failure(error: impl std::fmt::Display) -> FfiError {
    FfiError::Failure {
        reason: error.to_string(),
    }
}

impl DocumentProvider for Folder {
    fn list(&self, directory: String) -> Result<Vec<String>, FfiError> {
        std::fs::read_dir(self.0.join(directory))
            .map_err(failure)?
            .map(|entry| {
                entry
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .map_err(failure)
            })
            .collect()
    }
    fn is_directory(&self, path: String) -> Result<bool, FfiError> {
        std::fs::metadata(self.0.join(path))
            .map(|m| m.is_dir())
            .map_err(failure)
    }
    fn read(&self, path: String) -> Result<Vec<u8>, FfiError> {
        std::fs::read(self.0.join(path)).map_err(failure)
    }
    fn attributes(&self, path: String) -> Result<Metadata, FfiError> {
        let attributes = source::attributes(&self.0.join(path)).map_err(failure)?;
        Ok(Metadata {
            size: attributes.size,
            modified_ns: attributes.modified_ns,
        })
    }
    fn save(
        &self,
        path: String,
        expected: Option<Vec<u8>>,
        content: Vec<u8>,
    ) -> Result<(), FfiError> {
        source::save_version(&self.0.join(path), expected.as_deref(), &content).map_err(failure)
    }
    fn mkdir(&self, path: String) -> Result<(), FfiError> {
        source::create_dir(&self.0.join(path)).map_err(failure)
    }
    fn rename(&self, from: String, to: String) -> Result<(), FfiError> {
        source::rename(&self.0.join(from), &self.0.join(to)).map_err(failure)
    }
}

/// The Android app keeps one cache folder per process; each test binary gets a fresh one under
/// Cargo's target temporary directory, so no index survives from an earlier run.
fn cache_dir() -> &'static Path {
    static CACHE: OnceLock<PathBuf> = OnceLock::new();
    CACHE.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("parity-android-cache")
            .join(env!("CARGO_CRATE_NAME"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)
            .unwrap_or_else(|error| panic!("create {}: {error}", dir.display()));
        dir
    })
}

/// A fixture vault copied to a temporary folder and opened as the Android app opens a grant.
pub struct AndroidVault {
    pub vault: Arc<Vault>,
    _dir: tempfile::TempDir,
}

impl AndroidVault {
    /// The parity fixture vault: `docs/vault` plus `fixtures/parity/vault-extra`, under the grant
    /// `content://parity/<name>`.
    #[must_use]
    pub fn parity(name: &str) -> Self {
        Self::parity_grant(&format!("content://parity/{name}"))
    }

    /// The parity fixture vault under `grant`, a golden's grant when its values depend on the
    /// mount root.
    #[must_use]
    pub fn parity_grant(grant: &str) -> Self {
        Self::open(grant, datalith_vault::testing::copy_parity_vault)
    }

    /// The sample vault alone, as the desktop captures saw it.
    #[must_use]
    pub fn docs(name: &str) -> Self {
        Self::open(
            &format!("content://parity/{name}"),
            datalith_vault::testing::copy_docs_vault,
        )
    }

    fn open(grant: &str, copy: fn(&Path) -> std::io::Result<()>) -> Self {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("temporary folder: {error}"));
        copy(dir.path()).unwrap_or_else(|error| panic!("copy the fixture vault: {error}"));
        let vault = Vault::open(
            grant.to_owned(),
            Box::new(Folder(dir.path().to_owned())),
            cache_dir().to_string_lossy().into_owned(),
        )
        .unwrap_or_else(|error| panic!("open the fixture vault: {error}"));
        vault
            .await_index()
            .unwrap_or_else(|error| panic!("index the fixture vault: {error}"));
        Self { vault, _dir: dir }
    }
}
