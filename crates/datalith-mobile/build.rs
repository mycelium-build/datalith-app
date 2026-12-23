//! Embeds the documentation vault, as the desktop does, and the colours of the Datalith theme,
//! each role resolved from the theme as `assets/design/tokens.json` says.

// Recompile the build script itself if its inputs were restored with old mtimes.
const _: Option<&str> = option_env!("DATALITH_MOBILE_INPUTS");

#[path = "../../scripts/bundle_docs.rs"]
mod bundle_docs;

use std::fmt::Write as _;

use serde_json::Value;

/// The design system's roles behind the fields of `Palette` (src/palette.rs), in the same order.
const ROLES: [&str; 7] = [
    "surface",
    "surface-sunken",
    "text",
    "border",
    "pressed",
    "accent",
    "text-on-accent",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=DATALITH_MOBILE_INPUTS");
    bundle_docs::bundle_docs()?;

    let tokens = read("../../assets/design/tokens.json")?;
    let theme = read("../../assets/themes/datalith.json")?;
    let mut output = String::new();
    for variant in theme
        .get("themes")
        .and_then(Value::as_array)
        .ok_or("datalith.json has no themes")?
    {
        let name = match variant.get("mode").and_then(Value::as_str) {
            Some("light") => "LIGHT",
            Some("dark") => "DARK",
            _ => return Err("a Datalith theme is neither light nor dark".into()),
        };
        write!(output, "const {name}: Palette = Palette {{")?;
        for role in ROLES {
            let rgba = rgba(resolve(&tokens, variant, role)?)?;
            let (high, low) = (rgba >> 16, rgba & 0xFFFF);
            let field = role.replace('-', "_");
            write!(output, " {field}: 0x{high:04X}_{low:04X},")?;
        }
        let theme_id = format!("datalith-{}", name.to_lowercase());
        for role in [
            "surface-bar",
            "text-muted",
            "text-link",
            "hairline",
            "selection",
            "prio-a-ink",
            "prio-b-ink",
            "prio-c-ink",
            "prio-d-ink",
            "prio-e-ink",
        ] {
            let value = tokens
                .pointer("/color/tokens")
                .ok_or("missing colors")?
                .as_array()
                .and_then(|list| list.iter().find(|t| t["name"] == role))
                .and_then(|t| t.get("value")?.get(&theme_id)?.as_str())
                .ok_or_else(|| format!("missing {role}"))?;
            let color = rgba(value)?;
            let field = role.replace('-', "_");
            write!(
                output,
                " {field}: 0x{:04X}_{:04X},",
                color >> 16,
                color & 0xFFFF
            )?;
        }
        output.push_str(" };\n");
    }
    std::fs::write(
        std::path::Path::new(&std::env::var("OUT_DIR")?).join("palette.rs"),
        output,
    )?;
    Ok(())
}

fn read(path: &str) -> Result<Value, Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed={path}");
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

/// The first of the role's theme keys that the theme sets. The other ways the design system
/// resolves a role (`fallback`, `of`, `alpha`, `contrastFloor`) arrive with the first role that
/// needs one: until then such a role fails the build.
fn resolve<'a>(tokens: &Value, variant: &'a Value, role: &str) -> Result<&'a str, String> {
    let resolve = tokens
        .pointer("/color/tokens")
        .and_then(Value::as_array)
        .and_then(|roles| roles.iter().find(|token| token["name"] == role))
        .and_then(|token| token.get("resolve"))
        .ok_or_else(|| format!("tokens.json has no role {role}"))?;
    if resolve.as_object().is_none_or(|fields| fields.len() != 1) {
        return Err(format!(
            "{role}: only `theme` keys are resolved yet, not {resolve}"
        ));
    }
    resolve
        .get("theme")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find_map(|key| variant.get("colors")?.get(key)?.as_str())
        .ok_or_else(|| format!("the theme sets none of the keys of {role}"))
}

/// `#RRGGBB` or `#RRGGBBAA` as `0xRRGGBBAA`.
fn rgba(hex: &str) -> Result<u32, String> {
    let digits = hex.trim_start_matches('#');
    let value = u32::from_str_radix(digits, 16).map_err(|_| format!("{hex} is not a colour"))?;
    match digits.len() {
        6 => Ok(value << 8 | 0xFF),
        8 => Ok(value),
        _ => Err(format!("{hex} is not a colour")),
    }
}
