//! Search ranking as the desktop palette lists it (architecture §7.4).

use anyhow::Result;
use datalith_parity::{FixtureVault, desktop, golden};
use datalith_vault::testing::copy_parity_vault;

#[test]
fn search_ranking_matches_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    golden::check(
        "search_ranking",
        &desktop::search_ranking(&vault),
        golden::Tolerance::TIGHT,
    )
}

#[test]
fn search_presentation_matches_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    golden::check(
        "search_presentation",
        &desktop::search_presentation(&vault),
        golden::Tolerance::TIGHT,
    )
}
