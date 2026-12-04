//! Theme tokens against the desktop (architecture §7.4): every built-in variant as the core
//! resolves it for the gallery and `ThemeView`, against gpui-kit's resolution pinned by
//! datalith-parity (`fixtures/parity/golden/theme_tokens.json`).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking"
)]

mod support;

use datalith_native_core::catalog::SettingId;
use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, LayoutClass, PlatformKind, SettingControl, ThemeColors,
};
use serde_json::{Map, Value, json};
use support::{Tolerance, assert_matches, golden};

const THEME_TOKENS: &str = include_str!("../../../fixtures/parity/golden/theme_tokens.json");

/// One `0xRRGGBBAA` colour as the golden writes it: `[r, g, b, a]` in 0…1.
fn channels(rgba: u32) -> Value {
    json!(
        rgba.to_be_bytes()
            .iter()
            .map(|byte| f64::from(*byte) / 255.0)
            .collect::<Vec<_>>()
    )
}

/// The record's tokens by gpui-component's field name (its derived surfaces are the apps' own).
fn tokens(colors: &ThemeColors) -> Map<String, Value> {
    [
        ("background", colors.background),
        ("foreground", colors.foreground),
        ("border", colors.border),
        ("input", colors.input),
        ("muted", colors.muted),
        ("muted_foreground", colors.muted_foreground),
        ("primary", colors.primary),
        ("primary_foreground", colors.primary_foreground),
        ("secondary", colors.secondary),
        ("accent", colors.accent),
        ("link", colors.link),
        ("selection", colors.selection),
        ("caret", colors.caret),
        ("success", colors.success),
        ("warning", colors.warning),
        ("danger", colors.danger),
        ("info", colors.info),
        ("sidebar", colors.sidebar),
        ("sidebar_foreground", colors.sidebar_foreground),
        ("sidebar_border", colors.sidebar_border),
        ("sidebar_accent", colors.sidebar_accent),
        ("popover", colors.popover),
        ("title_bar", colors.title_bar),
        ("title_bar_border", colors.title_bar_border),
        ("overlay", colors.overlay),
    ]
    .into_iter()
    .map(|(field, rgba)| (field.to_owned(), channels(rgba)))
    .collect()
}

#[test]
fn theme_tokens_match_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.path().join("data").display().to_string(),
        cache_dir: dir.path().join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    });
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    let gallery = shell
        .snapshot()
        .settings
        .unwrap_or_default()
        .pages
        .into_iter()
        .flat_map(|page| page.groups)
        .flat_map(|group| group.rows)
        .find(|row| row.id == SettingId::ThemeBuiltIn)
        .map(|row| row.control);
    let Some(SettingControl::ThemeGallery { families }) = gallery else {
        panic!("the built-in themes are a gallery");
    };
    let golden = golden(THEME_TOKENS);
    let Value::Object(expected) = &golden else {
        panic!("the golden is an object");
    };
    let mut actual = Map::new();
    for variant in families.iter().flat_map(|family| &family.variants) {
        let Some(Value::Object(fields)) = expected.get(&variant.name) else {
            panic!("{} is not in the golden", variant.name);
        };
        let mine = tokens(&variant.colors);
        // Only the fields the record carries; the golden also pins the base colours.
        let picked: Map<String, Value> = fields
            .iter()
            .filter(|(field, _)| mine.contains_key(*field))
            .map(|(field, value)| (field.clone(), value.clone()))
            .collect();
        assert_eq!(picked.len(), mine.len(), "{}", variant.name);
        actual.insert(variant.name.clone(), Value::Object(mine));
        let expected_variant = Value::Object(picked);
        assert_matches(
            &variant.name,
            &expected_variant,
            &actual[&variant.name],
            // Colours travel as bytes: half of 1/255, plus gpui's HSL round trip.
            Tolerance {
                absolute: 0.004,
                relative: 0.0,
            },
        );
    }
    assert_eq!(
        actual.len(),
        expected.len(),
        "every built-in variant is offered"
    );
}
