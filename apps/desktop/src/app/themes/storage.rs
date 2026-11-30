use std::{fs, path::Path};

use anyhow::{Context as _, Result};
use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    ThemeDocument, ThemeFamily, ThemeLibrary, ThemeSource, ThemeVariant,
    model::{free_variant_name, next_id, valid_variant_name},
};

/// Loading keeps a usable theme even when some of its values are invalid.
#[derive(Debug)]
pub(super) enum LoadFailure {
    Read {
        theme: String,
        error: anyhow::Error,
    },
    /// Values dropped from a loaded theme, as `variant: group.key` paths.
    Ignored {
        theme: String,
        values: Vec<String>,
    },
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct StoredThemeSet {
    pub name: SharedString,
    pub author: Option<SharedString>,
    pub url: Option<SharedString>,
    pub themes: Vec<ThemeDocument>,
}

impl StoredThemeSet {
    /// Rename the family and its variant prefixes together when copying or replacing.
    pub(super) fn rename(&mut self, name: &str) {
        for document in &mut self.themes {
            let suffix = document
                .name()
                .strip_prefix(self.name.as_str())
                .unwrap_or_else(|| document.name());
            document.set_name(&format!("{name}{suffix}"));
        }
        self.name = name.to_owned().into();
    }
}

pub(super) fn read(path: &Path) -> Result<StoredThemeSet> {
    let text = fs::read_to_string(path)?;
    Ok(parse(serde_json::from_str(&text)?)?.0)
}

/// Repair a theme document; also returns the values that had to be dropped.
fn parse(value: Value) -> Result<(StoredThemeSet, Vec<String>)> {
    let (value, ignored) = datalith_core::theme::normalize(value, valid_fragment, valid_color)?;
    let mut set: StoredThemeSet = serde_json::from_value(value)?;
    for document in &mut set.themes {
        document.normalize_fonts();
    }
    Ok((set, ignored))
}

fn valid_color(value: &Value) -> bool {
    value
        .as_str()
        .is_none_or(|text| gpui_kit::component::try_parse_color(text).is_ok())
}

fn valid_fragment(key: &str, mut value: Value) -> bool {
    let mut fragment = serde_json::Map::new();
    if key == "highlight"
        && let Some(highlight) = value.as_object_mut()
    {
        highlight
            .entry("syntax")
            .or_insert_with(|| Value::Object(serde_json::Map::default()));
    }
    fragment.insert(key.into(), value);
    serde_json::from_value::<ThemeDocument>(Value::Object(fragment)).is_ok()
}

pub(super) fn merge_missing(value: &mut Value, defaults: &Value) {
    if let (Some(value), Some(defaults)) = (value.as_object_mut(), defaults.as_object()) {
        for (key, fallback) in defaults {
            let target = value.entry(key).or_insert(Value::Null);
            merge_missing(target, fallback);
        }
    } else if value.is_null() {
        *value = defaults.clone();
    }
}

impl ThemeLibrary {
    pub(super) fn load(&mut self) -> Vec<LoadFailure> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                return vec![LoadFailure::Read {
                    theme: "Custom themes".into(),
                    error: error.into(),
                }];
            }
        };
        let mut paths = Vec::new();
        let mut errors = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) if entry.path().extension().is_some_and(|ext| ext == "json") => {
                    paths.push(entry.path());
                }
                Ok(_) => {}
                Err(error) => errors.push(LoadFailure::Read {
                    theme: "Custom themes".into(),
                    error: error.into(),
                }),
            }
        }
        paths.sort();
        for path in paths {
            // The repaired theme stays in memory: the file is only written after an
            // edit, so hand-edited files keep their typos and unknown keys.
            let result = (|| -> Result<()> {
                let (mut set, ignored) = parse(serde_json::from_slice(&fs::read(&path)?)?)?;
                if self
                    .families
                    .iter()
                    .any(|f| f.name.eq_ignore_ascii_case(&set.name))
                {
                    set.rename(&self.suggested_copy_name(&set.name));
                }
                let theme = set.name.to_string();
                self.insert_set(set, ThemeSource::Custom(path.clone()))?;
                if !ignored.is_empty() {
                    errors.push(LoadFailure::Ignored {
                        theme,
                        values: ignored,
                    });
                }
                Ok(())
            })();
            if let Err(error) = result {
                errors.push(LoadFailure::Read {
                    theme: path.display().to_string(),
                    error,
                });
            }
        }
        errors
    }

    pub(super) fn insert_set(&mut self, set: StoredThemeSet, source: ThemeSource) -> Result<u64> {
        self.unique_name(&set.name, None)?;
        let mut variants = Vec::<ThemeVariant>::new();
        let multi = set.themes.len() > 1;
        for mut document in set.themes {
            let taken = |name: &str| {
                variants
                    .iter()
                    .chain(self.families.iter().flat_map(|family| &family.variants))
                    .any(|variant| variant.name().eq_ignore_ascii_case(name))
            };
            if !valid_variant_name(&set.name, document.name(), multi) || taken(document.name()) {
                document.set_name(&free_variant_name(&set.name, multi, taken));
            }
            variants.push(ThemeVariant {
                id: next_id(),
                document,
            });
        }
        anyhow::ensure!(!variants.is_empty(), "A theme needs at least one variant");
        let id = next_id();
        self.families.push(ThemeFamily {
            id,
            name: set.name.to_string(),
            author: set.author.map(|s| s.to_string()),
            url: set.url.map(|s| s.to_string()),
            variants,
            source,
            revision: 0,
            status: super::SaveStatus::Autosaved,
        });
        Ok(id)
    }
}

pub(super) fn write(path: &Path, set: &StoredThemeSet) -> Result<()> {
    crate::app::atomic_file::write(path, &serde_json::to_vec_pretty(set)?)
}

/// Keep a same-filesystem copy of the old bytes until both the new theme and
/// preference references have committed. Rollback needs only a rename, even if
/// serialization or a subsequent disk allocation becomes unavailable.
pub(super) fn replace_and_update(
    path: &Path,
    set: &StoredThemeSet,
    update: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let parent = path.parent().context("Theme path has no parent")?;
    let backup = parent.join(format!(".theme-{:032x}.backup", rand::random::<u128>()));
    fs::hard_link(path, &backup)?;
    let result = write(path, set).and_then(|()| update());
    if let Err(error) = result {
        fs::rename(&backup, path)
            .with_context(|| format!("Could not restore theme after {error}"))?;
        return Err(error);
    }
    let _ = fs::remove_file(backup);
    Ok(())
}

/// A reversible filesystem rename prevents a preference write failure from
/// losing the theme file or leaving its saved current references dangling.
pub(super) fn remove_and_update(path: &Path, update: impl FnOnce() -> Result<()>) -> Result<()> {
    let parent = path.parent().context("Theme path has no parent")?;
    let tombstone = parent.join(format!(".theme-{:032x}.removed", rand::random::<u128>()));
    fs::rename(path, &tombstone)?;
    if let Err(error) = update() {
        fs::rename(&tombstone, path)
            .with_context(|| format!("Could not restore theme after {error}"))?;
        return Err(error);
    }
    let _ = fs::remove_file(tombstone);
    Ok(())
}
