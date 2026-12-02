//! Icon parity (architecture §7.4, §12.8): every `IconId` is a drawing of the desktop's
//! `assets/icons`, the apps' icon list is the core's, and a concept the desktop also draws uses the
//! desktop's file.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    reason = "a test fails by panicking; goldens are indexed by key; indices come from find on ASCII"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use datalith_native_core::IconId;
use serde_json::{Map, Value, json};

const DESKTOP_ICONS: &str = include_str!("../../../fixtures/parity/golden/icons.json");

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The lines of `text` as Python's `str.splitlines()` cuts them.
fn split_lines(text: &str) -> Vec<&str> {
    const BREAKS: [char; 10] = [
        '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
        '\u{2029}',
    ];
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find(BREAKS) {
        lines.push(&rest[..index]);
        let after = &rest[index..];
        let width = if after.starts_with("\r\n") {
            2
        } else {
            after.chars().next().map_or(1, char::len_utf8)
        };
        rest = &after[width..];
    }
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

/// `scripts/txt2svg.py`'s conversion, rule for rule: what the desktop ships for `<name>.txt`.
/// `x` is a solid cell, `s` a cell at opacity 0.25, a space an empty one; the grid is at most
/// 7×7 and anything larger, empty or holding another character is refused.
fn txt2svg(name: &str, text: &str) -> Result<String, String> {
    let rows = split_lines(text);
    if rows.iter().all(|row| row.trim().is_empty()) {
        return Err(format!("{name}: icon is empty"));
    }
    let width = rows
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0);
    let height = rows.len();
    if width > 7 || height > 7 {
        return Err(format!(
            "{name}: grid is {width}x{height}, expected at most 7x7"
        ));
    }
    let (mut solid, mut half) = (String::new(), String::new());
    for (y, row) in rows.iter().enumerate() {
        for (x, mark) in row.chars().enumerate() {
            match mark {
                'x' => write!(solid, r#"<rect x="{x}" y="{y}" width="1" height="1"/>"#)
                    .map_err(|e| e.to_string())?,
                's' => write!(
                    half,
                    r#"<rect x="{x}" y="{y}" width="1" height="1" opacity="0.25"/>"#
                )
                .map_err(|e| e.to_string())?,
                ' ' => {}
                other => {
                    return Err(format!(
                        "{name}:{}:{}: unexpected character {other:?}",
                        y + 1,
                        x + 1
                    ));
                }
            }
        }
    }
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="7" viewBox="0 0 7 7" fill="currentColor" shape-rendering="crispEdges">{solid}{half}</svg>"#
    ))
}

#[test]
fn txt2svg_port_refuses_what_the_script_refuses() {
    let row = "x".repeat(7);
    assert!(txt2svg("ok", &[row.as_str(); 7].join("\n")).is_ok());
    assert!(txt2svg("eight rows", &[row.as_str(); 8].join("\n")).is_err());
    assert!(txt2svg("eight columns", "xxxxxxxx").is_err());
    assert!(txt2svg("empty", " \n  \n").is_err());
    assert!(txt2svg("other mark", "x o").is_err());
    assert_eq!(
        txt2svg("t", "sx\r\n x").as_deref(),
        Ok(concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="7" viewBox="0 0 7 7" "#,
            r#"fill="currentColor" shape-rendering="crispEdges">"#,
            r#"<rect x="1" y="0" width="1" height="1"/><rect x="1" y="1" width="1" height="1"/>"#,
            r#"<rect x="0" y="0" width="1" height="1" opacity="0.25"/></svg>"#
        ))
    );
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
        let expected =
            txt2svg(&format!("{stem}.txt"), &txt).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            icon.svg(),
            expected,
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

/// Every source file of `dir` with the extension `ext`, recursively.
fn sources(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
    {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        if path.is_dir() {
            sources(&path, ext, out);
        } else if path.extension().is_some_and(|e| e == ext) {
            out.push(path);
        }
    }
}

/// The text up to the next `"`.
fn quoted(text: &str) -> Option<&str> {
    text.split_once('"').map(|(value, _)| value)
}

/// The labels of Android's `enum class <Enum>(val label: String, …)` entries, keyed
/// `<Enum>.<Variant>`: an entry `<Variant>("<label>", …)` labels the action `<Enum>.<Variant>`.
fn enum_labels(text: &str, labels: &mut BTreeMap<String, String>) {
    for (index, _) in text.match_indices("enum class ") {
        let after = &text[index + "enum class ".len()..];
        let name: String = after
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if !after[name.len()..].starts_with("(val label: String") {
            continue;
        }
        let Some((_, body)) = after.split_once('{') else {
            continue;
        };
        let body = body.split(['}', ';']).next().unwrap_or_default();
        for entry in body.lines().map(str::trim) {
            if let Some((variant, rest)) = entry.split_once("(\"")
                && variant.chars().all(|c| c.is_ascii_alphanumeric())
                && let Some(label) = quoted(rest)
            {
                assert!(
                    !label.trim().is_empty(),
                    "{name}.{variant}: an action label must not be blank"
                );
                labels.insert(format!("{name}.{variant}"), label.to_owned());
            }
        }
    }
}

/// The `(label, icon stem)` pairs of the apps' legacy call sites, whitespace folded:
/// iOS `IconAction(icon: "<stem>", label: "<label>"`, `button("<stem>", label: "<label>"` and
/// `barItem("<stem>", label: "<label>"`; Android `Tool(R.drawable.<name>, "<label>"` (and
/// `Glyph`, `TodoTool`), `Action("<label>", R.drawable.<name>` and
/// `<Enum>.<Variant> to R.drawable.<name>`, labelled by `labels` ([`enum_labels`]).
fn labelled_icons(
    text: &str,
    android: bool,
    labels: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut pairs = Vec::new();
    if android {
        for (index, _) in text.match_indices("R.drawable.") {
            let after = &text[index + "R.drawable.".len()..];
            let name: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let stem = name.replace('_', "-");
            let before = &text[..index];
            if let Some(label) = after[name.len()..].strip_prefix(", \"").and_then(quoted) {
                pairs.push((label.to_owned(), stem));
            } else if let Some(label) = before
                .strip_suffix("\", ")
                .and_then(|before| before.rsplit_once("Action(\""))
                .map(|(_, label)| label)
                .filter(|label| !label.contains('"'))
            {
                pairs.push((label.to_owned(), stem));
            } else if let Some(before) = before.strip_suffix(" to ") {
                let start = before
                    .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                    .map_or(0, |at| at + 1);
                let action = &before[start..];
                // An action → icon table: every entry must be read, never skipped. An imported
                // variant (`Note to …`) is matched by its variant name, which must be unique.
                let label = if action.contains('.') {
                    labels.get(action).cloned()
                } else {
                    let suffix = format!(".{action}");
                    let mut found = labels.iter().filter(|(key, _)| key.ends_with(&suffix));
                    match (found.next(), found.next()) {
                        (Some((_, label)), None) => Some(label.clone()),
                        _ => None,
                    }
                };
                let label = label.unwrap_or_else(|| {
                    panic!("{action} → {name}: no `enum class` entry labels {action}")
                });
                pairs.push((label, stem));
            }
        }
    } else {
        for (index, _) in text.match_indices(", label: \"") {
            let Some(label) = quoted(&text[index + ", label: \"".len()..]) else {
                continue;
            };
            let Some((call, stem)) = text[..index]
                .strip_suffix('"')
                .and_then(|before| before.rsplit_once('"'))
            else {
                continue;
            };
            if call.ends_with("icon: ") || call.ends_with('(') {
                pairs.push((label.to_owned(), stem.to_owned()));
            }
        }
    }
    pairs
}

/// Labels that name different actions, each with its own icon, and those icons: "Back" is the
/// history's (`arrow-left`) and a settings page's way out (`chevron-left`); "Open" opens a base row
/// (`note`) or follows a link (`arrow-right`). Any other icon for them is a conflict.
const HOMONYMS: [(&str, &[&str]); 2] = [
    ("Back", &["arrow-left", "chevron-left"]),
    ("Open", &["arrow-right", "note"]),
];

/// Both apps draw one action with one icon (architecture §12.8). Until F5's command catalog names
/// the icon of every action, the apps' legacy call sites are read: a label drawn with two icons,
/// in one app or across both, fails.
#[test]
fn one_action_one_icon() {
    let apps = repo().join("apps");
    let mut icons: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut seen = [0_usize; 2];
    let mut labels = BTreeMap::new();
    for (app, ext, android) in [
        ("native-ios", "swift", false),
        ("native-android/app/src/main", "kt", true),
    ] {
        let mut files = Vec::new();
        sources(&apps.join(app), ext, &mut files);
        let texts: Vec<_> = files
            .into_iter()
            .map(|file| {
                let text = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{error}"));
                (file, text)
            })
            .collect();
        if android {
            for (_, text) in &texts {
                enum_labels(text, &mut labels);
            }
        }
        for (file, text) in texts {
            for (label, stem) in labelled_icons(&text, android, &labels) {
                seen[usize::from(android)] += 1;
                let place = file
                    .strip_prefix(&apps)
                    .unwrap_or(&file)
                    .display()
                    .to_string();
                icons
                    .entry(label)
                    .or_default()
                    .entry(stem)
                    .or_default()
                    .push(place);
            }
        }
    }
    assert!(
        seen.iter().all(|count| *count >= 10),
        "the call-site scan found too few labelled icons ({seen:?}): update labelled_icons"
    );
    let conflicts: Vec<String> = icons
        .iter()
        .filter(|(label, stems)| {
            HOMONYMS
                .iter()
                .find(|(homonym, _)| homonym == label)
                .map_or(stems.len() > 1, |(_, allowed)| {
                    stems.keys().any(|stem| !allowed.contains(&stem.as_str()))
                })
        })
        .map(|(label, stems)| format!("{label:?}: {stems:?}"))
        .collect();
    assert!(
        conflicts.is_empty(),
        "one action, several icons:\n{}",
        conflicts.join("\n")
    );
}
