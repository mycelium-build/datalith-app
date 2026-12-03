//! Wiki-link context and suggestion targets as the desktop editor computes them
//! (architecture §7.4, §11 decision 7).

use anyhow::Result;
use datalith_parity::{FixtureVault, desktop, golden};
use datalith_vault::testing::copy_parity_vault;

#[test]
fn wikilink_context_and_targets_match_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    golden::check(
        "wikilink_targets",
        &desktop::wikilink_targets(&vault)?,
        golden::Tolerance::TIGHT,
    )
}
