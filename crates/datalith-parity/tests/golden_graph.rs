//! Base graph model and layout as the desktop builds them (architecture §7.4).

use anyhow::Result;
use datalith_parity::{FixtureVault, desktop, golden};
use serde_json::Value;

#[test]
fn graph_model_matches_desktop() -> Result<()> {
    let vault = FixtureVault::parity()?;
    let models = desktop::GRAPHS
        .iter()
        .map(|(base, view)| desktop::graph_model(&vault, base, view))
        .collect::<Result<Vec<_>>>()?;
    golden::check(
        "graph_model",
        &Value::Array(models),
        golden::Tolerance::TIGHT,
    )
}

#[test]
fn graph_layout_matches_desktop() -> Result<()> {
    let vault = FixtureVault::parity()?;
    let layouts = desktop::GRAPHS
        .iter()
        .map(|(base, view)| desktop::graph_layout(&vault, base, view))
        .collect::<Result<Vec<_>>>()?;
    golden::check(
        "graph_layout",
        &Value::Array(layouts),
        golden::Tolerance::LAYOUT,
    )
}
