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
    base_views::check_read_only_base(&vault)?;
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

const TOUR: &str = include_str!("../../../../docs/vault/Tour.todotxt");

#[test]
fn tour_round_trip_keeps_every_byte() -> Result<()> {
    for source in [
        TOUR.to_owned(),
        TOUR.replace('\n', "\r\n"),
        format!("\n{TOUR}\n"),
    ] {
        let page = todo_page(&source, &TodoQuery::default());
        ensure!(page.total == 9 && page.completed == 1 && page.errors == 0);
        let mut saved = source.clone();
        for row in page.rows {
            saved = change_todo(
                &saved,
                TodoEdit::Edit {
                    line: row.line,
                    description: row.description,
                    priority: row.priority,
                    date: row.date,
                },
            )?
            .source;
        }
        ensure!(saved.as_bytes() == source.as_bytes());
    }
    Ok(())
}

#[test]
fn desktop_tour_filters_and_stable_root_sort() {
    // Desktop's workspace::visible_tasks sorts roots stably and keeps child 4 under root 3.
    // The UI crate links GPUI unconditionally. These are its flattened Tour line IDs.
    let ids = |q: &TodoQuery| {
        todo_page(TOUR, q)
            .rows
            .into_iter()
            .map(|r| r.line)
            .collect::<Vec<_>>()
    };
    for (sort, asc, desc) in [
        (
            TodoSort::Date,
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
        ),
        (
            TodoSort::Priority,
            vec![1, 2, 3, 4, 5, 6, 7, 8, 0],
            vec![0, 8, 7, 6, 5, 3, 4, 2, 1],
        ),
        (
            TodoSort::Description,
            vec![5, 2, 6, 7, 0, 1, 8, 3, 4],
            vec![3, 4, 8, 1, 0, 7, 6, 2, 5],
        ),
        (
            TodoSort::Project,
            vec![0, 2, 3, 4, 5, 6, 7, 8, 1],
            vec![1, 0, 2, 3, 4, 5, 6, 7, 8],
        ),
        (
            TodoSort::Context,
            vec![6, 7, 8, 5, 2, 3, 4, 0, 1],
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8],
        ),
    ] {
        let mut q = TodoQuery {
            sort,
            ..Default::default()
        };
        assert_eq!(ids(&q), asc);
        q.descending = true;
        assert_eq!(ids(&q), desc);
    }
    for (filter, expected) in [
        (TodoFilter::All, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]),
        (TodoFilter::Incomplete, vec![1, 2, 3, 4, 5, 6, 7, 8]),
        (TodoFilter::Completed, vec![0]),
        (TodoFilter::PriorityA, vec![1]),
        (TodoFilter::PriorityB, vec![2]),
        (TodoFilter::PriorityC, vec![3]),
    ] {
        assert_eq!(
            ids(&TodoQuery {
                filter,
                ..Default::default()
            }),
            expected
        );
    }
    let mut q = TodoQuery {
        search: "OVERVIEW".into(),
        tags: vec!["@guide".into()],
        ..Default::default()
    };
    assert_eq!(ids(&q), vec![3, 4]);
    q.collapsed.push(3);
    assert_eq!(ids(&q), vec![3]);
}

#[test]
fn task_edits_persist_as_todotxt_and_preserve_unrelated_lines() -> Result<()> {
    let source = "2026-99-01 invalid\r\nParent @home\r\n  old child\r\nOther  ";
    ensure!(todo_page(source, &TodoQuery::default()).errors == 1);
    let insert = change_todo(source, TodoEdit::Subtask { line: 1 })?;
    ensure!(insert.line == 3);
    let changed = change_todo(
        &insert.source,
        TodoEdit::Edit {
            line: insert.line,
            description: "child +desk due:Friday".into(),
            priority: Some("Z".into()),
            date: Some("2026-11-30".into()),
        },
    )?;
    ensure!(
        changed
            .source
            .contains("\r\n  (Z) 2026-11-30 child +desk due:Friday\r\n")
    );
    let marked = change_todo(&changed.source, TodoEdit::Toggle { line: insert.line })?;
    let unmarked = change_todo(&marked.source, TodoEdit::Toggle { line: insert.line })?;
    ensure!(unmarked.source == changed.source);
    let deleted = change_todo(&changed.source, TodoEdit::Delete { line: 1 })?;
    ensure!(deleted.source == "2026-99-01 invalid\r\nOther  ");
    let restored = change_todo(
        &deleted.source,
        TodoEdit::Restore {
            deleted: deleted.deleted.context("undo")?,
        },
    )?;
    ensure!(restored.source == changed.source);
    let added = change_todo(
        &restored.source,
        TodoEdit::Add {
            text: "(A) Item +office @home".into(),
        },
    )?;
    let page = todo_page(&added.source, &TodoQuery::default());
    let row = page
        .rows
        .iter()
        .find(|r| r.line == added.line)
        .context("added row")?;
    ensure!(
        row.priority.as_deref() == Some("A")
            && row.date.is_some()
            && row.tags == ["+office", "@home"]
    );
    Ok(())
}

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

#[test]
fn subtasks_append_after_descendants_and_delete_in_isolation() -> Result<()> {
    // Existing direct children can use different indent widths in a hand-edited file.
    let mixed = "Parent\n    First\n  Second\nNext";
    let appended = change_todo(mixed, TodoEdit::Subtask { line: 0 })?;
    let page = todo_page(&appended.source, &TodoQuery::default());
    ensure!(
        page.rows
            .iter()
            .find(|r| r.line == appended.line)
            .context("new sibling")?
            .depth
            == 1
    );
    ensure!(
        change_todo(
            &appended.source,
            TodoEdit::Delete {
                line: appended.line
            }
        )?
        .source
            == mixed
    );
    for unit in ["    ", "\t"] {
        let tour = format!(
            "(C) Try the search @guide\r\n{unit}Or use Overview.base\r\n{unit}{unit}Nested\r\n\r\nNext\r\n"
        );
        let added = change_todo(&tour, TodoEdit::Subtask { line: 0 })?;
        ensure!(added.line == 3);
        ensure!(
            added
                .source
                .lines()
                .nth(3)
                .unwrap_or_default()
                .starts_with(unit)
        );
        let nested = change_todo(&added.source, TodoEdit::Subtask { line: added.line })?;
        ensure!(
            nested
                .source
                .lines()
                .nth(4)
                .unwrap_or_default()
                .starts_with(&unit.repeat(2))
        );
        ensure!(change_todo(&nested.source, TodoEdit::Delete { line: added.line })?.source == tour);
        let leaf = change_todo(&tour, TodoEdit::Subtask { line: 4 })?;
        ensure!(leaf.source.starts_with(&tour));
        ensure!(
            leaf.source
                .strip_prefix(&tour)
                .is_some_and(|tail| tail.starts_with(unit))
        );
    }
    Ok(())
}
