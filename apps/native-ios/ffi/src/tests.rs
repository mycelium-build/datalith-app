use super::*;
use anyhow::{Context as _, Result, ensure};
use std::time::{Duration, Instant};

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
fn desktop_search_parity() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("docs");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault"),
        &root,
    )?;
    let vault = Vault::open(
        root.to_str().context("root")?,
        temp.path().to_str().context("temp")?,
    )?;
    let desktop_root = temp.path().join("desktop-docs");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault"),
        &desktop_root,
    )?;
    let desktop_catalog = VaultCatalog::open(&desktop_root, registered_file_types())?;
    let start = Instant::now();
    while vault.is_indexing() || desktop_catalog.state() == datalith_vault::CatalogState::Syncing {
        ensure!(
            start.elapsed() < Duration::from_secs(60),
            "catalog timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    for query in ["vault", "Markdown", "project"] {
        let hits = vault.search(query);
        let desktop = desktop_catalog.search(query);
        ensure!(!hits.is_empty(), "expected matches for {query}");
        for hit in hits.iter().take(3) {
            println!("{query}: {} {:.2}", hit.path, hit.score);
        }
        ensure!(
            hits.iter()
                .map(|h| (desktop_root.join(&h.path), h.score.to_bits()))
                .eq(desktop.into_iter().map(|h| (h.path, h.score.to_bits()))),
            "ranked paths or scores differ for {query}"
        );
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
    while vault.is_indexing() {
        ensure!(
            start.elapsed() < Duration::from_secs(60),
            "catalog timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    vault.write("Basics.md", "Heliotrope")?;
    ensure!(
        vault
            .search("Heliotrope")
            .iter()
            .any(|hit| hit.path == "Basics.md")
    );
    std::fs::write(root.join("Basics.md"), "Periwinkle")?;
    vault.refresh("Basics.md")?;
    ensure!(
        vault
            .search("Periwinkle")
            .iter()
            .any(|hit| hit.path == "Basics.md")
    );
    ensure!(vault.search("ab").is_empty());
    ensure!(vault.read("../outside").is_err());
    Ok(())
}

#[test]
fn source_ranges_survive_markup_and_surrogate_pairs() -> Result<()> {
    let text =
        "---\ntitle: 📝\n---\n# Hé😀\n\n**bold** and [[target|é😀]] then `bold`.\n\n- [x] last";
    let blocks = render_markdown(text);
    let encoded = text.encode_utf16().collect::<Vec<_>>();
    let extract = |range: TextRange| -> Result<String> {
        let start = usize::try_from(range.location)?;
        let end = start.saturating_add(usize::try_from(range.length)?);
        Ok(String::from_utf16(
            encoded.get(start..end).context("range outside source")?,
        )?)
    };
    for block in &blocks {
        ensure!(!extract(block.source)?.is_empty());
        for span in &block.spans {
            ensure!(extract(span.source)? == span.text, "{}", span.text);
        }
    }
    let alias = blocks
        .iter()
        .flat_map(|b| &b.spans)
        .find(|s| s.wiki)
        .context("wiki span")?;
    ensure!(alias.text == "é😀" && alias.target.as_deref() == Some("target"));
    Ok(())
}

#[test]
fn empty_blocks_do_not_consume_the_following_text() -> Result<()> {
    for text in [
        "```\n```\n\nAfter",
        "#\n\nAfter",
        "> quote\n> > deep\n> tail\n\nAfter",
    ] {
        let blocks = render_markdown(text);
        let last = blocks
            .last()
            .and_then(|block| block.spans.last())
            .context("last span")?;
        ensure!(last.text == "After");
        ensure!(last.source.location == units(text.strip_suffix("After").context("suffix")?));
        ensure!(last.source.length == 5);
    }
    Ok(())
}

#[test]
fn sample_vault_spans_point_into_their_own_blocks() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault");
    let mut folders = vec![root];
    while let Some(folder) = folders.pop() {
        for entry in folder.read_dir()? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "md") {
                continue;
            }
            let text = std::fs::read_to_string(&path)?;
            let encoded: Vec<_> = text.encode_utf16().collect();
            for block in render_markdown(&text) {
                for span in block.spans {
                    let start = span.source.location;
                    let end = start.saturating_add(span.source.length);
                    ensure!(
                        start >= block.source.location
                            && end <= block.source.location.saturating_add(block.source.length),
                        "{}: {:?} outside block {:?}",
                        path.display(),
                        span.text,
                        block.source
                    );
                    let raw = String::from_utf16(
                        encoded
                            .get(usize::try_from(start)?..usize::try_from(end)?)
                            .context("out of bounds")?,
                    )?;
                    ensure!(
                        raw == span.text
                            || span.text == "\n"
                            || raw.contains('&')
                            || raw.contains('\\'),
                        "{}: {:?} at {:?}, expected {:?}",
                        path.display(),
                        raw,
                        span.source,
                        span.text
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn file_actions_update_links_and_restore_exact_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("Source.md"), "[[Note#Heading|label]]")?;
    std::fs::write(dir.path().join("Note.md"), "é\r\n")?;
    let root = dir.path().to_str().context("temp")?;
    let vault = Vault::open(root, root)?;
    ensure!(vault.relocate("Note.md", "", "Target.md")? == "Target.md");
    ensure!(vault.read("Source.md")? == "[[Target#Heading|label]]");
    ensure!(vault.duplicate("Target.md")? == "Target 1.md");
    ensure!(vault.duplicate("Target.md")? == "Target 2.md");
    let folder = vault.create("", "Folder", NodeKind::Folder)?;
    let moved = vault.relocate("Target.md", &folder, "Target.md")?;
    let deleted = vault.delete(&folder)?;
    ensure!(!dir.path().join(&moved).exists());
    vault.restore(&deleted)?;
    ensure!(vault.read_bytes(&moved)? == "é\r\n".as_bytes());
    ensure!(vault.create("", "Source", NodeKind::Note).is_err());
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
    ensure!(vault.create("", "Other", NodeKind::Note).is_err());
    ensure!(vault.delete("Welcome.md").is_err());
    Ok(())
}

#[test]
fn empty_table_cells_keep_their_coordinates() -> Result<()> {
    let blocks = render_markdown(
        "| A | | |
|---|---|---|
| B | | |
",
    );
    let table = blocks.first().context("table")?;
    ensure!(
        table
            .spans
            .iter()
            .any(|span| span.row == 1 && span.column == 2 && span.text.is_empty())
    );
    Ok(())
}

#[test]
fn wiki_suggestions_exclude_source_and_insert_the_desktop_target() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    for name in [
        "Source.md",
        "folder/Unique.md",
        "first/Same.md",
        "second/Same.md",
    ] {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().context("parent")?)?;
        std::fs::write(path, "")?;
    }
    let vault = Vault::open(
        root.to_str().context("root")?,
        temp.path().to_str().context("temp")?,
    )?;
    let start = Instant::now();
    while vault.catalog.state() == datalith_vault::CatalogState::Syncing {
        ensure!(
            start.elapsed() < Duration::from_secs(60),
            "catalog timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    ensure!(vault.suggest("Un", "Source.md").is_empty());
    ensure!(vault.suggest("Sou", "Source.md").is_empty());
    let unique = vault.suggest("uni", "Source.md");
    ensure!(unique.len() == 1);
    let first = unique.first().context("missing unique")?;
    ensure!(vault.wiki_link_target(&first.path, &first.label) == "Unique");
    let matches = vault.suggest("SAM", "Source.md");
    ensure!(matches.len() == 2);
    for (item, expected) in matches.iter().zip(["first/Same", "second/Same"]) {
        ensure!(vault.wiki_link_target(&item.path, &item.label) == expected);
    }
    Ok(())
}
