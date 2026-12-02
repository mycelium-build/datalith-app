//! The shells commit no asset (architecture §7.4, §12.8): icons, the logo, fonts and themes come
//! from the desktop's `assets/` at build time, so neither app can carry its own copy.
#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::path::Path;
use std::process::Command;

use serde_json::Value;

const SHELLS: [&str; 2] = ["apps/native-ios", "apps/native-android"];

/// Images, vectors and fonts.
const ASSET_EXTENSIONS: [&str; 16] = [
    "svg", "png", "pdf", "jpg", "jpeg", "gif", "webp", "heic", "icns", "ico", "car", "ttf", "otf",
    "ttc", "woff", "woff2",
];

/// Asset catalogs and icon documents, which are folders.
const ASSET_FOLDERS: [&str; 5] = [".xcassets", ".imageset", ".appiconset", ".iconset", ".icon"];

/// The adaptive launcher icon: XML that only references the generated layers.
const ALLOWED: [&str; 2] = [
    "apps/native-android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml",
    "apps/native-android/app/src/main/res/mipmap-anydpi-v33/ic_launcher.xml",
];

fn repo() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Why `path` is an asset, or `None`.
fn asset_kind(path: &str) -> Option<&'static str> {
    if ALLOWED.contains(&path) {
        return None;
    }
    let components: Vec<&str> = path.split('/').collect();
    let name = components.last().copied().unwrap_or_default();
    let extension = name
        .rsplit_once('.')
        .map_or_else(String::new, |(_, extension)| extension.to_ascii_lowercase());
    if ASSET_EXTENSIONS.contains(&extension.as_str()) {
        return Some("an image, vector or font");
    }
    let folders = components
        .split_last()
        .map_or(&[][..], |(_, folders)| folders);
    if folders
        .iter()
        .any(|folder| folder.eq_ignore_ascii_case("icons"))
    {
        return Some("in an icon folder");
    }
    if folders
        .iter()
        .any(|folder| ASSET_FOLDERS.iter().any(|suffix| folder.ends_with(suffix)))
    {
        return Some("part of an asset catalog or icon document");
    }
    if folders.windows(2).any(|pair| {
        pair.first() == Some(&"res")
            && pair.get(1).is_some_and(|kind| {
                kind.starts_with("drawable") || kind.starts_with("mipmap") || *kind == "font"
            })
    }) {
        return Some("an Android drawable, mipmap or font resource");
    }
    if extension == "json" && is_theme(path) {
        return Some("a theme");
    }
    None
}

/// A theme file (`assets/themes/*.json`): a family with its `themes`, or one theme's `colors`.
fn is_theme(path: &str) -> bool {
    if path
        .split('/')
        .any(|folder| folder.eq_ignore_ascii_case("themes"))
    {
        return true;
    }
    let Ok(text) = std::fs::read_to_string(repo().join(path)) else {
        return false;
    };
    serde_json::from_str::<Value>(&text)
        .is_ok_and(|value| value.get("themes").is_some() || value.get("colors").is_some())
        || text.contains("\"themes\"")
}

#[test]
fn asset_kinds_are_recognised() {
    for path in [
        "apps/native-ios/Icons/share.svg",
        "apps/native-ios/Icons/share.txt",
        "apps/native-ios/AppIcon/datalith.icon/icon.json",
        "apps/native-ios/Generated/Icons.xcassets/Contents.json",
        "apps/native-android/app/src/main/res/drawable/gear.xml",
        "apps/native-android/app/src/main/res/drawable-nodpi/datalith.png",
        "apps/native-android/app/src/main/res/font/pixeloid.ttf",
        "apps/native-android/app/src/main/res/mipmap-hdpi/ic_launcher.webp",
        "apps/native-ios/Resources/themes/default.json",
    ] {
        assert!(asset_kind(path).is_some(), "{path} is an asset");
    }
    for path in [
        "apps/native-android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml",
        "apps/native-android/app/src/main/res/values/launcher.xml",
        "apps/native-ios/project.yml",
        "apps/native-ios/Datalith/ThemeLibrary.swift",
    ] {
        assert!(asset_kind(path).is_none(), "{path} is not an asset");
    }
}

#[test]
fn parity_shells_commit_no_asset() {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo())
        .args(["ls-files", "-z", "--"])
        .args(SHELLS)
        .output()
        .unwrap_or_else(|error| panic!("git ls-files: {error}"));
    assert!(
        output.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let files = String::from_utf8(output.stdout).unwrap_or_else(|error| panic!("{error}"));
    assert!(
        files.contains("apps/native-ios/") && files.contains("apps/native-android/"),
        "git ls-files lists neither shell"
    );
    let assets: Vec<String> = files
        .split('\0')
        .filter_map(|path| asset_kind(path).map(|kind| format!("{path}: {kind}")))
        .collect();
    assert!(
        assets.is_empty(),
        "the shells commit assets; take them from assets/ through tools/mobile-assets \
         (architecture §12.8):\n{}",
        assets.join("\n")
    );
}
