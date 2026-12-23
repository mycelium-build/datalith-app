//! Validate the bundled themes and keep just the inputs to the mobile colour roles.
const _: Option<&str> = option_env!("DATALITH_MOBILE_INPUTS");

#[path = "../../scripts/bundle_docs.rs"]
mod bundle_docs;

use serde_json::Value;
use std::{fmt::Write as _, fs, path::Path};

#[path = "notices/build.rs"]
mod notices;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=DATALITH_MOBILE_INPUTS");
    bundle_docs::bundle_docs()?;
    notices::bundle()?;
    notices::revision();
    let root = Path::new("../../assets/themes");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = fs::read_dir(root)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.sort_by_key(|file| {
        (
            file.file_stem().is_none_or(|s| s != "datalith"),
            file.clone(),
        )
    });
    let mut output =
        String::from("#[allow(clippy::unreadable_literal)] const BUILT_INS: &[Inputs] = &[\n");
    for file in files
        .iter()
        .filter(|p| p.extension().is_some_and(|s| s == "json"))
    {
        let set: Value = serde_json::from_slice(&fs::read(file)?)?;
        let family = set
            .get("name")
            .and_then(Value::as_str)
            .ok_or("missing family")?;
        for variant in set
            .get("themes")
            .and_then(Value::as_array)
            .ok_or("missing variants")?
        {
            let name = variant
                .get("name")
                .and_then(Value::as_str)
                .ok_or("missing variant name")?;
            let dark = match variant.get("mode").and_then(Value::as_str) {
                Some("dark") => true,
                Some("light") => false,
                _ => return Err(format!("invalid mode for {name}").into()),
            };
            let square = variant.get("radius").and_then(Value::as_f64) == Some(0.);
            let colors = variant.get("colors").ok_or("missing colors")?;
            writeln!(
                output,
                "Inputs {{family:{family:?},name:{name:?},dark:{dark},square:{square},"
            )?;
            for (field, keys) in [
                ("surface", "background"),
                ("sunken", "muted.background"),
                ("bar", "title_bar.background background"),
                ("text", "foreground"),
                ("muted", "muted.foreground"),
                ("link", "link.foreground link primary.background"),
                ("accent", "primary.background"),
                ("on_accent", "primary.foreground"),
                ("border", "border"),
                ("hairline", "title_bar.border border"),
                ("selection", "list.active.background"),
                ("secondary", "secondary.background"),
                ("red", "base.red"),
                ("yellow", "base.yellow"),
                ("warning", "warning.background base.yellow"),
                ("danger", "danger.background base.red"),
                ("green", "base.green"),
                ("cyan", "base.cyan"),
                ("blue", "base.blue"),
            ] {
                let hex = keys
                    .split_whitespace()
                    .find_map(|k| colors.get(k).and_then(Value::as_str))
                    .ok_or_else(|| format!("{name}: missing {keys}"))?;
                writeln!(output, "{field}:{},", rgba(hex)?)?;
            }
            let pressed = colors
                .get("secondary.active.background")
                .and_then(Value::as_str)
                .map(rgba)
                .transpose()?;
            writeln!(output, "pressed:{pressed:?}}},")?;
        }
    }
    output.push_str("];\n");
    fs::write(
        Path::new(&std::env::var("OUT_DIR")?).join("palette.rs"),
        output,
    )?;
    Ok(())
}

fn rgba(hex: &str) -> Result<u32, String> {
    let digits = hex.trim_start_matches('#');
    let value = u32::from_str_radix(digits, 16).map_err(|_| format!("{hex} is not a colour"))?;
    match digits.len() {
        6 => Ok(value << 8 | 0xFF),
        8 => Ok(value),
        _ => Err(format!("{hex} is not a colour")),
    }
}
