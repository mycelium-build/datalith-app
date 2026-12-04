use super::*;
use anyhow::{Context as _, Result, ensure};
use std::time::{Duration, Instant};

/// The vault-relative paths the catalog finds for `query` (search moved to the core in S4C).
fn search(vault: &Vault, query: &str) -> Vec<String> {
    datalith_vault::search::presentation::searchable(query).map_or_default(|query| {
        vault
            .catalog
            .search(query)
            .into_iter()
            .filter_map(|hit| relative(&vault.root, &hit.path))
            .collect()
    })
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for item in src.read_dir()? {
        let entry = item?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let target_file = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target_file)?;
        } else {
            std::fs::copy(entry.path(), target_file)?;
        }
    }
    Ok(())
}

#[test]
fn search_refreshes_after_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    std::fs::write(root.join("Basics.md"), "Initial")?;
    let vault = Vault::open(
        root.to_str().context("root")?,
        root.to_str().context("temp")?,
    )?;
    let start = Instant::now();
    while vault.catalog.state() == datalith_vault::CatalogState::Syncing {
        ensure!(
            start.elapsed() < Duration::from_secs(60),
            "catalog timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    vault.write("Basics.md", "Heliotrope")?;
    ensure!(
        search(&vault, "Heliotrope")
            .iter()
            .any(|path| path == "Basics.md")
    );
    std::fs::write(root.join("Basics.md"), "Periwinkle")?;
    vault.refresh("Basics.md")?;
    ensure!(
        search(&vault, "Periwinkle")
            .iter()
            .any(|path| path == "Basics.md")
    );
    ensure!(search(&vault, "ab").is_empty());
    ensure!(vault.read("../outside").is_err());
    Ok(())
}

#[test]
fn relocate_updates_links_and_keeps_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("Source.md"), "[[Note#Heading|label]]")?;
    std::fs::write(dir.path().join("Note.md"), "é\r\n")?;
    std::fs::create_dir(dir.path().join("Folder"))?;
    let root = dir.path().to_str().context("temp")?;
    let vault = Vault::open(root, root)?;
    ensure!(vault.relocate("Note.md", "", "Target.md")? == "Target.md");
    ensure!(vault.read("Source.md")? == "[[Target#Heading|label]]");
    let moved = vault.relocate("Target.md", "Folder", "Target.md")?;
    ensure!(moved == "Folder/Target.md");
    ensure!(vault.read_bytes(&moved)? == "é\r\n".as_bytes());
    ensure!(vault.relocate("Folder/Target.md", "", "Source.md").is_err());
    Ok(())
}

#[test]
fn documentation_uses_virtual_resources_and_rejects_mutations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(
        DOCUMENTATION.root().to_str().context("docs")?,
        dir.path().to_str().context("temp")?,
    )?;
    ensure!(!vault.writable() && vault.name() == DOCUMENTATION.name());
    ensure!(vault.tree()?.iter().any(|node| node.path == "Welcome.md"));
    ensure!(!vault.read("Welcome.md")?.is_empty());
    ensure!(vault.write("Welcome.md", "replacement").is_err());
    ensure!(vault.relocate("Welcome.md", "", "Other.md").is_err());
    base_views::check_read_only_base(&vault)?;
    Ok(())
}

const TOUR: &str = include_str!("../../../../docs/vault/Tour.todotxt");

#[test]
fn read_only_todo_in_a_writable_vault_rejects_atomic_replacement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    std::fs::create_dir(&root)?;
    let path = root.join("Tour.todotxt");
    std::fs::write(&path, TOUR)?;
    let mut permissions = path.metadata()?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions)?;
    let vault = Vault::open(
        root.to_str().context("root")?,
        dir.path().to_str().context("data")?,
    )?;
    ensure!(vault.writable());
    ensure!(vault.write("Tour.todotxt", "overwritten").is_err());
    ensure!(vault.read("Tour.todotxt")? == TOUR);
    Ok(())
}

mod base_views;
