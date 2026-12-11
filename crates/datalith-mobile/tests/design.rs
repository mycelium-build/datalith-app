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
