//! The core resolves each colour role as the design system does (`assets/design/tokens.json`).
#![allow(
    clippy::tests_outside_test_module,
    clippy::unwrap_used,
    clippy::indexing_slicing
)]

use datalith_mobile::palette;

#[test]
fn the_palette_matches_the_design_system_in_datalith_light_and_dark() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/design/tokens.json"
    );
    let tokens: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let role = |name: &str, theme: &str| {
        let hex = tokens["color"]["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .find(|token| token["name"] == name)
            .unwrap()["value"][theme]
            .as_str()
            .unwrap()
            .trim_start_matches('#')
            .to_owned();
        let hex = if hex.len() == 6 { hex + "ff" } else { hex };
        u32::from_str_radix(&hex, 16).unwrap()
    };
    for (dark, theme) in [(false, "datalith-light"), (true, "datalith-dark")] {
        let colors = palette(dark);
        assert_eq!(colors.surface, role("surface", theme), "{theme} surface");
        assert_eq!(
            colors.surface_sunken,
            role("surface-sunken", theme),
            "{theme} surface-sunken"
        );
        assert_eq!(colors.border, role("border", theme), "{theme} border");
        assert_eq!(colors.pressed, role("pressed", theme), "{theme} pressed");
        assert_eq!(colors.text, role("text", theme), "{theme} text");
        assert_eq!(colors.accent, role("accent", theme), "{theme} accent");
        assert_eq!(
            colors.text_on_accent,
            role("text-on-accent", theme),
            "{theme} text-on-accent"
        );
    }
}

#[test]
fn runtime_variants_match_every_reference_role() {
    let variants = datalith_mobile::built_in_themes();
    assert_eq!(variants.len(), 30);
    assert_eq!(
        variants
            .iter()
            .map(|t| &t.family)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        16
    );
    let design: serde_json::Value =
        serde_json::from_str(include_str!("../../../assets/design/tokens.json")).unwrap();
    // Frozen from an independent evaluation of tokens.json on every bundled theme,
    // with the missing secondary active colour read from GPUI's applied config.
    let mut fixtures = include_str!("themes.tsv").lines();
    let roles = fixtures.next().unwrap();
    assert_eq!(fixtures.clone().count(), variants.len());
    for line in fixtures {
        let (name, expected) = line.split_once('\t').unwrap();
        let p = variants.iter().find(|t| t.name == name).unwrap().colors;
        let actual = [
            p.surface,
            p.surface_sunken,
            p.text,
            p.border,
            p.pressed,
            p.accent,
            p.text_on_accent,
            p.surface_bar,
            p.text_muted,
            p.text_link,
            p.hairline,
            p.selection,
            p.warning,
            p.prio_a_ink,
            p.prio_b_ink,
            p.prio_c_ink,
            p.prio_d_ink,
            p.prio_e_ink,
        ];
        assert_eq!(actual.len(), expected.split_whitespace().count());
        for ((key, color), hex) in roles
            .split_whitespace()
            .skip(1)
            .zip(actual)
            .zip(expected.split_whitespace())
        {
            assert_eq!(format!("{color:08x}"), hex, "{name} {key}");
        }
    }
    for reference in design["color"]["themes"].as_array().unwrap() {
        let name = reference["name"].as_str().unwrap().replace('é', "e");
        let p = variants.iter().find(|t| t.name == name).unwrap().colors;
        for (role, value) in [
            ("surface", p.surface),
            ("surface-sunken", p.surface_sunken),
            ("surface-bar", p.surface_bar),
            ("text", p.text),
            ("text-muted", p.text_muted),
            ("text-link", p.text_link),
            ("text-on-accent", p.text_on_accent),
            ("accent", p.accent),
            ("selection", p.selection),
            ("warning", p.warning),
            ("pressed", p.pressed),
            ("border", p.border),
            ("hairline", p.hairline),
            ("prio-a-ink", p.prio_a_ink),
            ("prio-b-ink", p.prio_b_ink),
            ("prio-c-ink", p.prio_c_ink),
            ("prio-d-ink", p.prio_d_ink),
            ("prio-e-ink", p.prio_e_ink),
        ] {
            let token = design["color"]["tokens"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == role)
                .unwrap();
            let hex = token["value"][reference["id"].as_str().unwrap()]
                .as_str()
                .unwrap();
            let mut expected = hex.trim_start_matches('#').to_owned();
            if expected.len() == 6 {
                expected.push_str("ff");
            }
            assert_eq!(format!("{value:08x}"), expected, "{name} {role}");
        }
    }
}

#[test]
fn choices_are_independent_guarded_and_keep_global_fonts() {
    use datalith_mobile::{
        VaultError, choose_theme, current_theme, read_settings, set_setting, start,
    };
    let dir = std::env::temp_dir().join(format!("mobile-theme-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    start(dir.to_string_lossy().into_owned());
    set_setting("reading".into(), None, "Spectral".into()).unwrap();
    choose_theme(true, None, "Matrix".into()).unwrap();
    assert!(current_theme(true).unwrap().variant.square);
    assert!(matches!(
        choose_theme(true, None, "Catppuccin Mocha".into()),
        Err(VaultError::Conflict)
    ));
    choose_theme(true, Some("Matrix".into()), "Catppuccin Mocha".into()).unwrap();
    assert!(!current_theme(true).unwrap().variant.square);
    assert!(choose_theme(false, None, "Matrix".into()).is_err());
    set_setting("lightTheme".into(), None, "Lost".into()).unwrap();
    let choice = current_theme(false).unwrap();
    assert_eq!(choice.variant.colors, palette(false));
    assert!(choice.message.unwrap().contains("Lost"));
    choose_theme(false, choice.saved, "Catppuccin Latte".into()).unwrap();
    assert_eq!(
        current_theme(false).unwrap().variant.name,
        "Catppuccin Latte"
    );
    assert_eq!(
        current_theme(true).unwrap().variant.name,
        "Catppuccin Mocha"
    );
    check_personal_themes();
    assert_eq!(read_settings().unwrap()["reading"], "Spectral");
    std::fs::remove_dir_all(dir).unwrap();
}

fn check_personal_themes() {
    use datalith_mobile::{
        VaultError, built_in_themes, choose_theme, current_theme, delete_theme, import_theme,
        personal_themes, theme_import_limit,
    };
    let builtins = built_in_themes();
    let mut compared = 0usize;
    for file in
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/themes")).unwrap()
    {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let added = import_theme(std::fs::read(path).unwrap()).unwrap();
        let family = added.family.strip_suffix(" - Copy").unwrap();
        for variant in &added.variants {
            let original = builtins
                .iter()
                .find(|t| {
                    t.family == family && t.name == variant.name.replacen(&added.family, family, 1)
                })
                .unwrap();
            assert_eq!(variant.colors, original.colors, "{}", original.name);
            assert_eq!(variant.dark, original.dark);
            assert_eq!(variant.square, original.square);
            compared = compared.checked_add(1).unwrap();
        }
        delete_theme(&added.family, &added.revision).unwrap();
    }
    assert_eq!(compared, builtins.len());
    assert!(personal_themes().unwrap().is_empty());
    assert!(import_theme(b"{".to_vec()).is_err());
    assert!(
        import_theme(vec![
            b' ';
            usize::try_from(theme_import_limit())
                .unwrap()
                .checked_add(1)
                .unwrap()
        ])
        .is_err()
    );
    assert!(
        import_theme(br#"{"name":"Failed","themes":[{"name":"same"},{"name":"Same"}]}"#.to_vec())
            .is_err()
    );
    let json=serde_json::json!({"name":"Example","themes":[{"mode":"light","radius":-1,"fonts":{"code":3},"colors":{"primary.foreground":"oops","base.red":"red-500/60"},"highlight":{"syntax":{"comment":{"color":"oops"}}}},{"mode":"dark","radius":0,"colors":{"background":"#012f","foreground":"#abcd","border":"blue-500/60","primary.background":"#00GG00"}}]}).to_string();
    let added = import_theme(json.as_bytes().to_vec()).unwrap();
    assert_eq!(
        added.ignored,
        [
            "Example Variant 1: colors.primary.foreground",
            "Example Variant 1: fonts.code",
            "Example Variant 1: highlight.syntax.comment",
            "Example Variant 1: radius",
            "Example Variant 2: colors.primary.background"
        ]
    );
    let night = &added.variants[1];
    assert!(night.dark && night.square);
    assert_eq!(night.colors.surface, 0x0011_22ff);
    assert_eq!(night.colors.text, 0xaabb_ccdd);
    assert_eq!(night.colors.border & 255, 153);
    let extra = import_theme(json.as_bytes().to_vec()).unwrap();
    assert_eq!(extra.family, "Example - Copy");
    assert_eq!(personal_themes().unwrap().len(), 2);
    assert!(matches!(
        delete_theme("Example", &extra.revision),
        Err(VaultError::Conflict)
    ));
    assert!(delete_theme("Datalith", "").is_err());
    choose_theme(true, current_theme(true).unwrap().saved, night.name.clone()).unwrap();
    assert_eq!(current_theme(true).unwrap().variant.colors, night.colors);
    let deleted = delete_theme(&added.family, &added.revision).unwrap();
    let choice = current_theme(true).unwrap();
    assert!(choice.message.is_some());
    assert_eq!(choice.variant.colors, palette(true));
    assert_eq!(deleted.undo().unwrap().revision, added.revision);
    assert_eq!(current_theme(true).unwrap().variant.colors, night.colors);
    assert!(matches!(deleted.undo(), Err(VaultError::Conflict)));
    let undo = delete_theme(&added.family, &added.revision).unwrap();
    let new = import_theme(br#"{"name":"Example"}"#.to_vec()).unwrap();
    assert!(matches!(undo.undo(), Err(VaultError::Conflict)));
    assert!(matches!(
        delete_theme("Example", &added.revision),
        Err(VaultError::Conflict)
    ));
    assert_eq!(personal_themes().unwrap()[0].revision, new.revision);
}

#[test]
fn danger_matches_each_desktop_theme() {
    let themes = datalith_mobile::built_in_themes();
    let mut checked = 0;
    for file in std::fs::read_dir("../../assets/themes").unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let family: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for variant in family["themes"].as_array().unwrap() {
            let name = variant["name"].as_str().unwrap();
            let colors = &variant["colors"];
            let hex = colors["danger.background"]
                .as_str()
                .unwrap_or_else(|| colors["base.red"].as_str().unwrap());
            let mut expected = hex.to_ascii_lowercase();
            if expected.len() == 7 {
                expected.push_str("ff");
            }
            let mobile = themes.iter().find(|t| t.name == name).unwrap();
            assert_eq!(format!("#{:08x}", mobile.colors.danger), expected, "{name}");
            checked += 1;
        }
    }
    assert_eq!(checked, themes.len());
}
