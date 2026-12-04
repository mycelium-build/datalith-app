//! A theme file's colour tokens as gpui-component resolves them (`Theme::apply_config`): the
//! desktop's side of `theme_tokens_match_desktop` (datalith-parity pins them for Datalith Native).

use std::{collections::BTreeMap, rc::Rc};

use anyhow::Result;
use gpui_kit::{
    Rgba,
    component::{Theme, ThemeSet},
};

/// Per variant of the family in `json`, by variant name: every `ThemeColor` field, as sRGB
/// `[r, g, b, a]` in 0…1.
///
/// # Errors
/// When `json` is not a theme family gpui-component reads.
pub fn resolved(json: &str) -> Result<BTreeMap<String, BTreeMap<String, [f32; 4]>>> {
    let set: ThemeSet = serde_json::from_str(json)?;
    let mut out = BTreeMap::new();
    for config in set.themes {
        let mut theme = Theme::default();
        let name = config.name.to_string();
        theme.apply_config(&Rc::new(config));
        let serde_json::Value::Object(fields) = serde_json::to_value(theme.colors)? else {
            continue;
        };
        let mut tokens = BTreeMap::new();
        for (field, value) in fields {
            if let Ok(color) = serde_json::from_value::<gpui_kit::Hsla>(value) {
                let rgba = Rgba::from(color);
                tokens.insert(field, [rgba.r, rgba.g, rgba.b, rgba.a]);
            }
        }
        out.insert(name, tokens);
    }
    Ok(out)
}
