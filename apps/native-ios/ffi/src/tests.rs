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
