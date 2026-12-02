//! Themes imported from desktop. Names remain unique across built-in and
//! imported variants because font overrides are keyed by variant name.
use super::{Preferences, THEMES};
use anyhow::{Context as _, ensure};
use gpui_kit::component::theme::ThemeSet;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Deserialize)]
pub(super) struct Imported {
    set: ThemeSet,
    /// Desktop's additional font roles, indexed by the final variant name.
    fonts: BTreeMap<String, BTreeMap<String, String>>,
}

impl Preferences {
    pub(super) fn themes(&self) -> impl Iterator<Item = &ThemeSet> {
        self.imports
            .iter()
            .map(|theme| &theme.set)
            .chain(THEMES.iter())
    }

    pub(super) fn theme_font(&self, variant: &str, role: &str) -> Option<&String> {
        self.imports
            .iter()
            .find_map(|theme| theme.fonts.get(variant))?
            .get(role)
    }

    pub(super) fn read_import(&self, json: &str) -> anyhow::Result<Imported> {
        #[derive(Deserialize)]
        struct DesktopRoles {
            #[serde(default)]
            fonts: BTreeMap<String, String>,
        }
        #[derive(Deserialize)]
        struct DesktopSet {
            themes: Vec<DesktopRoles>,
        }

        let mut set: ThemeSet = serde_json::from_str(json).context("Invalid theme JSON")?;
        let roles: DesktopSet = serde_json::from_str(json)?;
        ensure!(!set.themes.is_empty(), "The file has no theme variants");
        let original = set.name.trim().to_owned();
        ensure!(!original.is_empty(), "The theme needs a name");
        let taken = |name: &str| self.themes().any(|t| t.name.eq_ignore_ascii_case(name));
        let mut name = original.clone();
        if taken(&name) {
            name = format!("{original} - Copy");
            let mut copy = 2_u32;
            while taken(&name) {
                name = format!("{original} - Copy {copy}");
                copy = copy
                    .checked_add(1)
                    .context("Too many copies of this theme")?;
            }
        }
        let mut variants: HashSet<_> = self
            .themes()
            .flat_map(|t| &t.themes)
            .map(|v| v.name.to_lowercase())
            .collect();
        let mut fonts = BTreeMap::new();
        for (variant, desktop) in set.themes.iter_mut().zip(roles.themes) {
            let old = variant.name.trim();
            ensure!(!old.is_empty(), "A theme variant needs a name");
            let label = if name == original {
                old.to_owned()
            } else {
                let suffix = old.strip_prefix(&original).unwrap_or(old).trim();
                if suffix.is_empty() {
                    name.clone()
                } else {
                    format!("{name} {suffix}")
                }
            };
            ensure!(
                variants.insert(label.to_lowercase()),
                "Duplicate theme variant ‘{label}’"
            );
            if !desktop.fonts.is_empty() {
                fonts.insert(label.clone(), desktop.fonts);
            }
            variant.name = label.into();
        }
        set.name = name.into();
        Ok(Imported { set, fonts })
    }

    pub(super) fn store_import(&mut self, theme: Imported) -> anyhow::Result<()> {
        let dir = crate::DATA.get().context("Theme storage is unavailable")?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        let all: Vec<_> = self.imports.iter().chain(std::iter::once(&theme)).collect();
        serde_json::to_writer(file.as_file(), &all)?;
        file.persist(dir.join(".mobile-themes.json"))?;
        self.imports.push(theme);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn importing_a_builtin_copy_preserves_its_variant_names_and_fonts() -> anyhow::Result<()> {
        let p = Preferences::default();
        let copy = p.read_import(r#"{"name":"Datalith","themes":[{"name":"Datalith Light","fonts":{"reading":"Serif"}},{"name":"Datalith Dark","mode":"dark"}]}"#)?;
        ensure!(copy.set.name.as_ref() == "Datalith - Copy");
        ensure!(
            copy.fonts
                .get("Datalith - Copy Light")
                .and_then(|roles| roles.get("reading"))
                .is_some_and(|font| font == "Serif")
        );
        ensure!(
            copy.set
                .themes
                .get(1)
                .is_some_and(|v| v.name.as_ref() == "Datalith - Copy Dark")
        );
        ensure!(p.read_import("{}").is_err());
        ensure!(
            p.read_import(r#"{"name":"X","themes":[{"name":"Y"},{"name":"y"}]}"#)
                .is_err()
        );
        Ok(())
    }
}
