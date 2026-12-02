//! Icon parity (architecture §7.4, §12.8): every `IconId` is a drawing of the desktop's
//! `assets/icons`, the apps' icon list is the core's, and a concept the desktop also draws uses the
//! desktop's file.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use datalith_native_core::IconId;
use serde_json::{Map, Value, json};

const DESKTOP_ICONS: &str = include_str!("../../../fixtures/parity/golden/icons.json");

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A 7×7 grid, one string per row: `x` solid, `s` half, space empty (`scripts/txt2svg.py`).
fn txt_grid(text: &str) -> Vec<String> {
    let mut rows: Vec<String> = text.lines().map(|row| format!("{row:<7}")).collect();
    rows.resize(7, " ".repeat(7));
    rows
}

/// The same grid read back from the SVG `scripts/txt2svg.py` writes.
fn svg_grid(name: &str, svg: &str) -> Vec<String> {
    let mut cells = vec![vec![' '; 7]; 7];
    for rect in svg.split("<rect").skip(1) {
        let attribute = |key: &str| {
            rect.split_once(&format!(" {key}=\""))
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(value, _)| value)
        };
        let coordinate = |key: &str| -> usize {
            attribute(key)
                .and_then(|value| value.parse().ok())
                .filter(|value| *value < 7)
                .unwrap_or_else(|| panic!("{name}: a <rect> has no {key} inside the 7×7 grid"))
        };
        assert_eq!(attribute("width"), Some("1"), "{name}: cells are 1×1");
        assert_eq!(attribute("height"), Some("1"), "{name}: cells are 1×1");
        let mark = match attribute("opacity") {
            None => 'x',
            Some("0.25") => 's',
            Some(other) => panic!("{name}: opacity {other} is neither solid nor half"),
        };
        let cell = &mut cells[coordinate("y")][coordinate("x")];
        assert_eq!(*cell, ' ', "{name}: a cell is painted twice");
        *cell = mark;
    }
    cells.into_iter().map(String::from_iter).collect()
}

/// `fixtures/parity/manifest.json`'s icon list: what `tools/mobile-assets` generates for the apps.
fn manifest_icons() -> Value {
    Value::Array(
        IconId::ALL
            .iter()
            .map(|icon| json!({ "id": icon.name(), "stem": icon.stem() }))
            .collect(),
    )
}

#[test]
fn parity_icons_exist_and_are_fresh() {
    let icons = repo().join("assets/icons");
    for icon in IconId::ALL {
        let stem = icon.stem();
        let txt = std::fs::read_to_string(icons.join(format!("{stem}.txt"))).unwrap_or_else(|_| {
            panic!("assets/icons/{stem}.txt is missing: draw it and run uv run scripts/txt2svg.py")
        });
        assert_eq!(
            svg_grid(stem, icon.svg()),
            txt_grid(&txt),
            "assets/icons/{stem}.svg is stale: run uv run scripts/txt2svg.py assets/icons/{stem}.txt"
        );
    }

    // The apps' icon list is the core's: UPDATE_GOLDEN=1 rewrites it, other keys untouched.
    let path = repo().join("fixtures/parity/manifest.json");
    let mut manifest: Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let expected = manifest_icons();
    if std::env::var_os("UPDATE_GOLDEN").is_some_and(|value| value == "1") {
        assert!(
            std::env::var_os("CI").is_none(),
            "UPDATE_GOLDEN=1 is refused when CI is set: regenerate the manifest locally"
        );
        manifest.insert("icons".to_owned(), expected);
        let mut text = serde_json::to_string_pretty(&Value::Object(manifest))
            .unwrap_or_else(|error| panic!("{error}"));
        text.push('\n');
        std::fs::write(&path, text).unwrap_or_else(|error| panic!("{error}"));
        return;
    }
    assert_eq!(
        manifest.get("icons"),
        Some(&expected),
        "fixtures/parity/manifest.json lists other icons than IconId: run \
         UPDATE_GOLDEN=1 cargo test -p datalith-native-core --test parity_icons"
    );
}

/// The concepts mobile shows that the desktop draws with an icon of its own (`DatalithIcon`).
/// The desktop's overrides of lucide icons are matched by file name. F5's catalog names these
/// icons on its commands.
const SHARED_CONCEPTS: [(&str, IconId); 14] = [
    ("Note", IconId::Note),
    ("Todo", IconId::Todo),
    ("Graph", IconId::Graph),
    ("Image", IconId::Image),
    ("File", IconId::File),
    ("Pen", IconId::Pen),
    ("Funnel", IconId::Funnel),
    ("ArrowUpAz", IconId::ArrowUpAz),
    ("ArrowDownAz", IconId::ArrowDownAz),
    ("Settings", IconId::Gear),
    ("Base", IconId::Base),
    ("Link", IconId::Link),
    ("Download", IconId::Download),
    ("Contrast", IconId::Contrast),
];

#[test]
fn icons_match_desktop() {
    let desktop: Value = serde_json::from_str(DESKTOP_ICONS)
        .unwrap_or_else(|error| panic!("unreadable golden: {error}"));
    let concepts = desktop["concepts"]
        .as_object()
        .unwrap_or_else(|| panic!("the golden has no concepts"));
    let drawings: BTreeMap<&str, &str> = desktop["drawings"]
        .as_object()
        .unwrap_or_else(|| panic!("the golden has no drawings"))
        .iter()
        .map(|(stem, svg)| (stem.as_str(), svg.as_str().unwrap_or_default()))
        .collect();

    for (concept, icon) in SHARED_CONCEPTS {
        assert_eq!(
            concepts.get(concept).and_then(Value::as_str),
            Some(icon.stem()),
            "the desktop draws {concept} with another file than {}",
            icon.stem()
        );
    }
    for icon in IconId::ALL {
        let svg = icon.svg();
        if let Some(desktop_svg) = drawings.get(icon.stem()) {
            // The same file as the desktop's, so the same drawing.
            assert_eq!(
                svg,
                *desktop_svg,
                "{} differs from the desktop's",
                icon.stem()
            );
        } else {
            // A drawing the desktop lacks must not be a renamed copy of one it has.
            let copy = drawings
                .iter()
                .find(|(_, desktop_svg)| **desktop_svg == svg);
            assert!(
                copy.is_none(),
                "{} is a copy of the desktop's {}: use IconId for that file",
                icon.stem(),
                copy.map_or("", |(stem, _)| *stem)
            );
        }
    }
}
