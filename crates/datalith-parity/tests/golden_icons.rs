//! The icons the desktop draws, pinned for Datalith Native (architecture §7.4, §12.8).

use anyhow::{Context as _, Result};
use datalith_parity::golden::{self, Tolerance};
use datalith_ui::icons::{DatalithIcon, ICON_ASSETS};
use serde_json::{Map, Value, json};

/// `icons/<stem>.svg` → `<stem>`.
fn stem(path: &str) -> Result<&str> {
    path.strip_prefix("icons/")
        .and_then(|name| name.strip_suffix(".svg"))
        .with_context(|| format!("{path} is not an icon of assets/icons"))
}

/// Which file the desktop draws for each concept, and every file it draws.
///
/// A concept is a `DatalithIcon` variant (`Settings` draws `gear`), or, for the icons that override
/// gpui-component's lucide set, the lucide name, which is the file stem. `drawings` holds each
/// file's SVG, so the core can tell a renamed copy of a desktop icon from a new drawing.
#[test]
fn icons_match_desktop() -> Result<()> {
    let mut concepts = Map::new();
    for icon in DatalithIcon::ALL {
        concepts.insert(format!("{icon:?}"), json!(stem(icon.file())?));
    }
    let mut drawings = Map::new();
    for (path, svg) in ICON_ASSETS {
        let stem = stem(path)?;
        if !DatalithIcon::ALL.iter().any(|icon| icon.file() == *path) {
            concepts.insert(stem.to_owned(), json!(stem));
        }
        drawings.insert(stem.to_owned(), json!(svg));
    }
    let actual = json!({
        "concepts": Value::Object(concepts),
        "drawings": Value::Object(drawings),
    });
    golden::check("icons", &actual, Tolerance::TIGHT)
}
