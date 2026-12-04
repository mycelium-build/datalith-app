//! Base views as the desktop shows them (architecture §7.4).

use anyhow::Result;
use datalith_parity::{FixtureVault, desktop, golden};
use datalith_vault::testing::copy_parity_vault;

#[test]
fn base_table_matches_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    golden::check(
        "base_table",
        &desktop::base_views(&vault, &desktop::BASE_TABLES)?,
        golden::Tolerance::TIGHT,
    )
}

#[test]
fn base_list_and_cards_match_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    golden::check(
        "base_list_and_cards",
        &desktop::base_views(&vault, &desktop::BASE_LISTS_AND_CARDS)?,
        golden::Tolerance::TIGHT,
    )
}

#[test]
fn kanban_matches_desktop() -> Result<()> {
    let vault = FixtureVault::open(copy_parity_vault)?;
    let (base, view) = desktop::KANBAN;
    golden::check(
        "kanban",
        &desktop::kanban(&vault, base, view)?,
        golden::Tolerance::TIGHT,
    )
}
