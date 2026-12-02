//! `mobile-assets <ios|android> <out-dir>`: the icon, logo and font resources of one mobile app,
//! generated from the desktop's `assets/` folder, the only source of truth (architecture §12.8).
//!
//! The icon list is `fixtures/parity/manifest.json`, which `datalith-native-core` writes from its
//! `IconId` enum; the drawings are `assets/icons/<stem>.svg`.
//!
//! iOS, under `<out-dir>`:
//! - `Icons.xcassets/<stem>.imageset/`: the SVG unchanged, template rendering, vector preserved;
//! - `IconAssets.swift`: `IconId.assetName`, the image set of every icon.
//!
//! Android, under `<out-dir>`:
//! - `res/drawable/<stem_with_underscores>.xml`: a 7×7 `VectorDrawable`, one path per opacity;
//! - `res/drawable/datalith.xml`, `launcher_foreground.xml`, `launcher_monochrome.xml`: the logo
//!   of `assets/logo/stable/datalith.svg` in the app and as the adaptive launcher icon's layers;
//! - `res/font/pixeloid.ttf`, `pixeloid_bold.ttf`: both Pixeloid files of `assets/fonts`;
//! - `kotlin/build/mycelium/datalith/core/IconAssets.kt`: `IconId.drawable`, the drawable of every
//!   icon.
//!
//! The app icon of iOS is `assets/logo/stable/datalith.icon`, referenced in place by `project.yml`,
//! and so are the iOS fonts. Files are written only when their content changes.

mod svg;
mod sync;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};
use sync::Outputs;

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "usage: mobile-assets <ios|android> <out-dir>";

/// The Android app's resource package (`namespace` in `app/build.gradle.kts`).
const ANDROID_R_PACKAGE: &str = "build.mycelium.datalith.android";
/// The package of the core's Kotlin bindings (`crates/datalith-native-core/uniffi.toml`).
const CORE_KOTLIN_PACKAGE: &str = "build.mycelium.datalith.core";
/// The logo the apps show, the Stable channel's (architecture §12.8).
const LOGO: &str = "assets/logo/stable/datalith.svg";
/// Both Pixeloid files, with their Android resource names.
const FONTS: [(&str, &str); 2] = [
    ("assets/fonts/Pixeloid/PixeloidSans.ttf", "pixeloid.ttf"),
    (
        "assets/fonts/Pixeloid/PixeloidSans-Bold.ttf",
        "pixeloid_bold.ttf",
    ),
];
/// Android's adaptive icon canvas, in dp, and how the 32-cell logo sits on it: two units per
/// cell, centred, so the monolith stays inside the 66 dp safe zone.
const LAUNCHER_CANVAS: u32 = 108;
const LAUNCHER_SCALE: u32 = 2;
const LAUNCHER_OFFSET: u32 = 22;

/// One entry of the manifest's icon list, with its drawing.
struct Icon {
    /// The `IconId` variant, as Rust spells it.
    id: String,
    stem: String,
    svg: String,
    art: svg::PixelArt,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mobile-assets: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    let [platform, out] = args else {
        return Err(USAGE.to_owned());
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let icons = read_icons(&root)?;
    let outputs = match platform.as_str() {
        "ios" => ios(&icons)?,
        "android" => android(&root, &icons)?,
        _ => return Err(USAGE.to_owned()),
    };
    let changed = sync::write(Path::new(out), &outputs)?;
    println!(
        "mobile-assets: {platform}: {} icons, {changed} files changed in {out}",
        icons.len()
    );
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
}

fn read_text(path: &Path) -> Result<String> {
    String::from_utf8(read(path)?).map_err(|_| format!("{} is not UTF-8", path.display()))
}

fn read_icons(root: &Path) -> Result<Vec<Icon>> {
    let manifest_path = root.join("fixtures/parity/manifest.json");
    let manifest: Value = serde_json::from_str(&read_text(&manifest_path)?)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let entries = manifest
        .get("icons")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| format!("{} has no icon list", manifest_path.display()))?;
    entries
        .iter()
        .map(|entry| {
            let field = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| format!("manifest icon {entry} has no {key}"))
            };
            let (id, stem) = (field("id")?, field("stem")?);
            if !id.starts_with(|c: char| c.is_ascii_uppercase())
                || !id.chars().all(|c| c.is_ascii_alphanumeric())
            {
                return Err(format!("manifest icon id {id} is not a Rust variant name"));
            }
            if stem.is_empty()
                || !stem
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return Err(format!("manifest icon stem {stem} is not a file stem"));
            }
            let svg = read_text(&root.join("assets/icons").join(format!("{stem}.svg")))?;
            let art = svg::parse(&format!("{stem}.svg"), &svg)?;
            if art.size != 7 || art.cells.iter().any(|cell| cell.fill.is_some()) {
                return Err(format!("{stem}.svg is not a 7×7 currentColor icon"));
            }
            Ok(Icon { id, stem, svg, art })
        })
        .collect()
}

/// `ArrowUpAz` → `arrowUpAz`, the case `UniFFI` gives Swift enum cases.
fn swift_case(id: &str) -> String {
    let mut chars = id.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_ascii_lowercase().to_string() + chars.as_str()
    })
}

/// `ArrowUpAz` → `ARROW_UP_AZ`, the case `UniFFI` gives Kotlin enum entries.
fn kotlin_case(id: &str) -> String {
    let mut out = String::new();
    let mut previous_lower = false;
    for c in id.chars() {
        if c.is_ascii_uppercase() && previous_lower {
            out.push('_');
        }
        previous_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c.to_ascii_uppercase());
    }
    out
}

/// `arrow-up-a-z` → `arrow_up_a_z`, a valid Android resource name.
fn android_name(stem: &str) -> String {
    stem.replace('-', "_")
}

fn json_file(value: &Value) -> Result<Vec<u8>> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text.into_bytes())
}

fn ios(icons: &[Icon]) -> Result<Outputs> {
    let catalog = PathBuf::from("Icons.xcassets");
    let mut outputs = Outputs {
        owned_dirs: vec![catalog.clone()],
        ..Outputs::default()
    };
    let info = json!({ "author": "xcode", "version": 1 });
    outputs.add(
        catalog.join("Contents.json"),
        json_file(&json!({ "info": info }))?,
    );
    let mut swift = String::from(
        "// Generated by tools/mobile-assets from fixtures/parity/manifest.json. Do not edit.\n\
         // Every IconId maps to its image set in Icons.xcassets (architecture §12.8).\n\n\
         extension IconId {\n    \
         /// The image set of this icon: `Image(icon.assetName)`, `UIImage(named: icon.assetName)`.\n    \
         var assetName: String {\n        \
         switch self {\n",
    );
    for icon in icons {
        let set = catalog.join(format!("{}.imageset", icon.stem));
        let file = format!("{}.svg", icon.stem);
        outputs.add(set.join(&file), icon.svg.clone());
        outputs.add(
            set.join("Contents.json"),
            json_file(&json!({
                "images": [{ "filename": file, "idiom": "universal" }],
                "info": info,
                "properties": {
                    "preserves-vector-representation": true,
                    "template-rendering-intent": "template",
                },
            }))?,
        );
        writeln!(
            swift,
            "        case .{}: return \"{}\"",
            swift_case(&icon.id),
            icon.stem
        )
        .map_err(|e| e.to_string())?;
    }
    swift.push_str("        }\n    }\n}\n");
    outputs.add("IconAssets.swift", swift);
    Ok(outputs)
}

fn android(root: &Path, icons: &[Icon]) -> Result<Outputs> {
    let drawable = PathBuf::from("res/drawable");
    let font = PathBuf::from("res/font");
    let mut outputs = Outputs {
        owned_dirs: vec![drawable.clone(), font.clone()],
        ..Outputs::default()
    };
    let mut kotlin = format!(
        "// Generated by tools/mobile-assets from fixtures/parity/manifest.json. Do not edit.\n\
         // Every IconId maps to its vector drawable (architecture §12.8).\n\
         package {CORE_KOTLIN_PACKAGE}\n\n\
         import androidx.annotation.DrawableRes\n\
         import {ANDROID_R_PACKAGE}.R\n\n\
         /** The vector drawable of this icon: `painterResource(icon.drawable)`. */\n\
         val IconId.drawable: Int\n    \
         @DrawableRes get() = when (this) {{\n"
    );
    for icon in icons {
        let name = android_name(&icon.stem);
        let source = format!("assets/icons/{}.svg", icon.stem);
        outputs.add(
            drawable.join(format!("{name}.xml")),
            vector(&source, &icon.art, 16, icon.art.size, Placement::IDENTITY)?,
        );
        writeln!(
            kotlin,
            "        IconId.{} -> R.drawable.{name}",
            kotlin_case(&icon.id)
        )
        .map_err(|e| e.to_string())?;
    }
    kotlin.push_str("    }\n");
    let kotlin_dir: PathBuf = std::iter::once("kotlin")
        .chain(CORE_KOTLIN_PACKAGE.split('.'))
        .collect();
    outputs.add(kotlin_dir.join("IconAssets.kt"), kotlin);

    let logo = svg::parse(LOGO, &read_text(&root.join(LOGO))?)?;
    if logo.cells.iter().any(|cell| cell.fill.is_none()) {
        return Err(format!("{LOGO}: every cell needs its own colour"));
    }
    outputs.add(
        drawable.join("datalith.xml"),
        vector(LOGO, &logo, logo.size, logo.size, Placement::IDENTITY)?,
    );
    let launcher = Placement {
        scale: LAUNCHER_SCALE,
        offset: LAUNCHER_OFFSET,
    };
    if launcher_end(logo.size) != Some(LAUNCHER_CANVAS) {
        return Err(format!(
            "{LOGO}: a {} cell logo does not fill the launcher canvas",
            logo.size
        ));
    }
    outputs.add(
        drawable.join("launcher_foreground.xml"),
        vector(LOGO, &logo, LAUNCHER_CANVAS, LAUNCHER_CANVAS, launcher)?,
    );
    // The themed (monochrome) layer: the logo's shape in one colour, which the system tints.
    let silhouette = svg::PixelArt {
        size: logo.size,
        cells: logo
            .cells
            .iter()
            .map(|cell| svg::Cell {
                fill: Some("#ffffff".to_owned()),
                opacity: None,
                ..cell.clone()
            })
            .collect(),
    };
    outputs.add(
        drawable.join("launcher_monochrome.xml"),
        vector(
            LOGO,
            &silhouette,
            LAUNCHER_CANVAS,
            LAUNCHER_CANVAS,
            launcher,
        )?,
    );
    for (source, name) in FONTS {
        outputs.add(font.join(name), read(&root.join(source))?);
    }
    Ok(outputs)
}

/// The launcher canvas the logo needs: the logo plus a margin on both sides.
fn launcher_end(size: u32) -> Option<u32> {
    size.checked_mul(LAUNCHER_SCALE)?
        .checked_add(LAUNCHER_OFFSET.checked_mul(2)?)
}

/// Where cells land in a vector's viewport: `cell * scale + offset`.
#[derive(Clone, Copy)]
struct Placement {
    scale: u32,
    offset: u32,
}

impl Placement {
    const IDENTITY: Self = Self {
        scale: 1,
        offset: 0,
    };

    fn at(self, cell: u32) -> Result<u32> {
        cell.checked_mul(self.scale)
            .and_then(|value| value.checked_add(self.offset))
            .ok_or_else(|| "cell coordinate overflows".to_owned())
    }

    fn length(self, cells: u32) -> Result<u32> {
        cells
            .checked_mul(self.scale)
            .ok_or_else(|| "cell length overflows".to_owned())
    }
}

/// An Android `VectorDrawable` of `art`, one path per paint (colour and opacity).
fn vector(
    source: &str,
    art: &svg::PixelArt,
    size_dp: u32,
    viewport: u32,
    placement: Placement,
) -> Result<Vec<u8>> {
    let mut xml = format!(
        "<!-- Generated by tools/mobile-assets from {source}. Do not edit. -->\n\
         <vector xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    \
         android:width=\"{size_dp}dp\" android:height=\"{size_dp}dp\"\n    \
         android:viewportWidth=\"{viewport}\" android:viewportHeight=\"{viewport}\">\n"
    );
    for ((fill, opacity), runs) in svg::runs(art) {
        let mut data = String::new();
        for (x, y, length) in runs {
            let width = placement.length(length)?;
            write!(
                data,
                "M{},{}h{width}v{}h-{width}z",
                placement.at(x)?,
                placement.at(y)?,
                placement.scale
            )
            .map_err(|e| e.to_string())?;
        }
        writeln!(
            xml,
            "    <path android:fillColor=\"{}\" android:fillAlpha=\"{}\"\n        \
             android:pathData=\"{data}\" />",
            fill.as_deref().unwrap_or("#ffffff"),
            opacity.as_deref().unwrap_or("1")
        )
        .map_err(|e| e.to_string())?;
    }
    xml.push_str("</vector>\n");
    Ok(xml.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::{android_name, kotlin_case, swift_case};

    #[test]
    fn names_follow_uniffi_and_android() {
        assert_eq!(swift_case("ArrowUpAz"), "arrowUpAz");
        assert_eq!(swift_case("Gear"), "gear");
        assert_eq!(kotlin_case("ArrowUpAz"), "ARROW_UP_AZ");
        assert_eq!(kotlin_case("TriangleAlert"), "TRIANGLE_ALERT");
        assert_eq!(android_name("arrow-up-a-z"), "arrow_up_a_z");
    }
}
