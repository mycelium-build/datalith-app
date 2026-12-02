//! Search ranking as the desktop palette lists it (architecture §7.4).

use anyhow::Result;
use datalith_parity::{FixtureVault, desktop, golden};

#[test]
fn search_ranking_matches_desktop() -> Result<()> {
    let vault = FixtureVault::parity()?;
    golden::check(
        "search_ranking",
        &desktop::search_ranking(&vault),
        golden::Tolerance::TIGHT,
    )
}
