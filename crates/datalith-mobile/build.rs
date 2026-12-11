//! Embeds the documentation vault, as the desktop does, and the colours of the Datalith theme.

#[path = "../../scripts/bundle_docs.rs"]
mod bundle_docs;

use std::fmt::Write as _;

/// Each field of `Palette` (src/palette.rs) and the theme key the design system gives its role.
const ROLES: [(&str, &str); 4] = [
    ("surface", "background"),
    ("text", "foreground"),
    ("accent", "primary.background"),
    ("text_on_accent", "primary.foreground"),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    bundle_docs::bundle_docs()?;

    let path = "../../assets/themes/datalith.json";
    println!("cargo:rerun-if-changed={path}");
    let theme: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let mut output = String::new();
    for variant in theme
        .get("themes")
        .and_then(serde_json::Value::as_array)
        .ok_or("datalith.json has no themes")?
    {
        let name = match variant.get("mode").and_then(serde_json::Value::as_str) {
            Some("light") => "LIGHT",
            Some("dark") => "DARK",
            _ => return Err("a Datalith theme is neither light nor dark".into()),
        };
        write!(output, "const {name}: Palette = Palette {{")?;
        for (field, role) in ROLES {
            let hex = variant
                .pointer(&format!("/colors/{role}"))
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| format!("{name} has no {role} colour"))?;
            let rgba = rgba(hex)?;
            let (high, low) = (rgba >> 16, rgba & 0xFFFF);
            write!(output, " {field}: 0x{high:04X}_{low:04X},")?;
        }
        output.push_str(" };\n");
    }
    std::fs::write(
        std::path::Path::new(&std::env::var("OUT_DIR")?).join("palette.rs"),
        output,
    )?;
    Ok(())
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
