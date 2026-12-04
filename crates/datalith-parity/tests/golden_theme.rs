//! The colour tokens of every built-in theme variant as the desktop resolves them through
//! gpui-kit, pinned for Datalith Native (architecture §7.4: `theme_tokens_match_desktop`).

use std::collections::BTreeMap;

use anyhow::Result;
use datalith_parity::golden::{self, Tolerance};
use serde_json::{Map, Value, json};

/// The tokens the core resolves, by gpui-component's `ThemeColor` field name.
fn fields() -> Vec<&'static str> {
    datalith_core::theme::color::resolve(&BTreeMap::new(), false)
        .into_keys()
        .collect()
}

#[test]
fn theme_tokens_match_desktop() -> Result<()> {
    let fields = fields();
    let mut variants = Map::new();
    for family in datalith_core::theme::BUILT_INS {
        for (variant, tokens) in datalith_ui::theme_tokens::resolved(family)? {
            let mut picked = Map::new();
            for field in &fields {
                let rgba = tokens
                    .get(*field)
                    .ok_or_else(|| anyhow::anyhow!("{variant}: gpui has no {field}"))?;
                picked.insert((*field).to_owned(), json!(rgba));
            }
            variants.insert(variant, Value::Object(picked));
        }
    }
    // Hex colours go through gpui's HSL on the desktop: a channel may move by a fraction of 1/255.
    let tolerance = Tolerance {
        absolute: 0.003,
        relative: 0.0,
    };
    golden::check("theme_tokens", &Value::Object(variants), tolerance)
}
