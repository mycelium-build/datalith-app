//! The Base slice's rules (S6C; §11 decisions 9 to 13), on the sample vault's `Overview.base` and
//! `examples/bases/Library.base`: views and their memory, the table, list, cards and board, cell
//! editing, the board's moves and new cards, the definition through the editor, and a read-only
//! vault.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking"
)]

use std::path::{Path, PathBuf};

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, BaseBody, BaseGrid, BaseView, CommandId, DocumentBody, EditorInput,
    LayoutClass, PlatformKind, SheetView, TextRange,
};

const LIBRARY: &str = "examples/bases/Library.base";

fn config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// The core with a writable copy of the sample vault open.
fn sample(dir: &Path) -> (TestShell, PathBuf) {
    let vault = dir.join("vault");
    datalith_vault::testing::copy_docs_vault(&vault).unwrap_or_else(|error| panic!("{error}"));
    open_folder(dir, &vault)
}

fn open_folder(dir: &Path, vault: &Path) -> (TestShell, PathBuf) {
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(config(dir));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    (shell, vault)
}

/// A vault of one Base over one book, as `BaseShortcutTests` writes it.
fn books(dir: &Path) -> (TestShell, PathBuf) {
    let vault = dir.join("books");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(
        vault.join("Library.base"),
        "views:\n  - type: table\n    name: Books\n    order: [file.name, rating, read]\n  - type: list\n    name: Queue\n    order: [file.name, rating]\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(
        vault.join("Book.md"),
        "---\nrating: 3\nread: false\n---\nBody",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = open_folder(dir, &vault);
    open(&mut shell, "Library.base");
    (shell, vault)
}

fn open(shell: &mut TestShell, path: &str) {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
}

fn select(shell: &mut TestShell, view: &str) {
    shell.dispatch(Action::BaseViewSelected {
        name: view.to_owned(),
    });
}

fn command(shell: &mut TestShell, id: CommandId) {
    shell.dispatch(Action::Command { id });
}

fn base(shell: &TestShell) -> BaseView {
    match shell.snapshot().document.map(|document| document.body) {
        Some(DocumentBody::Base { base }) => base,
        other => panic!("no Base shown: {other:?}"),
    }
}

fn grid(shell: &TestShell) -> BaseGrid {
    match base(shell).body {
        BaseBody::Table { grid }
        | BaseBody::List { grid, .. }
        | BaseBody::Cards { grid }
        | BaseBody::Kanban { grid } => grid,
        other => panic!("no rows: {other:?}"),
    }
}

fn sheet(shell: &TestShell) -> Option<SheetView> {
    shell.snapshot().shell.and_then(|view| view.sheet)
}

fn bar(shell: &TestShell) -> Vec<String> {
    shell
        .snapshot()
        .bars
        .filter(|bars| bars.visible)
        .map_or_default(|bars| bars.bar.items.into_iter().map(|item| item.key).collect())
}

fn disk(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{error}"))
}

#[test]
fn views_show_as_the_desktop_lays_them_out() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = sample(dir.path());
    // Overview.base opens on its first view, a graph.
    open(&mut shell, "Overview.base");
    let overview = base(&shell);
    assert_eq!(overview.view.as_deref(), Some("Wiki"));
    assert!(matches!(overview.body, BaseBody::Graph { .. }));
    assert_eq!(overview.header.items[0].key, "base.views");
    command(&mut shell, CommandId::BaseViews);
    let Some(SheetView::BaseViews { views, .. }) = sheet(&shell) else {
        panic!("no views sheet");
    };
    let names: Vec<_> = views
        .iter()
        .map(|view| (view.name.as_str(), view.selected))
        .collect();
    assert_eq!(names, [("Wiki", true), ("Notes", false)]);
    select(&mut shell, "Notes");
    assert!(sheet(&shell).is_none(), "a choice closes the sheet");
    let notes = grid(&shell);
    assert_eq!(notes.title_column, Some(0));
    assert_ne!(notes.groups[0].rows.len(), 0);

    open(&mut shell, LIBRARY);
    select(&mut shell, "Library by status");
    let table = grid(&shell);
    let titles: Vec<_> = table
        .groups
        .iter()
        .filter_map(|group| group.title.clone())
        .collect();
    assert!(
        titles.iter().any(|title| title.starts_with("reading (")),
        "{titles:?}"
    );
    select(&mut shell, "Recently touched");
    let list = grid(&shell);
    assert_eq!(list.groups[0].rows[0].marker.as_deref(), Some("1. "));
    assert!(matches!(
        base(&shell).body,
        BaseBody::List { indent: true, .. }
    ));
    select(&mut shell, "Covers");
    let cards = grid(&shell);
    let card = &cards.groups[0].rows[0];
    assert!(card.cover.is_some(), "{card:?}");
    assert!(card.line.is_some(), "a card's muted line: {card:?}");
    select(&mut shell, "Reading board");
    let board = grid(&shell);
    assert!(board.groups.iter().all(|group| group.heading.is_some()));
    assert!(
        board
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .all(|row| row.movable)
    );
    assert_eq!(
        bar(&shell),
        [
            "nav.back",
            "nav.forward",
            "kanban.new_card",
            "base.edit_definition"
        ]
    );
}

/// The view shown is kept per Base: ← →, the sidebar and a relaunch show it again.
#[test]
fn a_base_shows_the_view_it_was_left_on() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = sample(dir.path());
    open(&mut shell, LIBRARY);
    select(&mut shell, "Covers");
    shell.dispatch(Action::BaseRowOpened {
        path: grid(&shell).groups[0].rows[0].path.clone(),
    });
    command(&mut shell, CommandId::NavBack);
    assert_eq!(base(&shell).view.as_deref(), Some("Covers"));
    open(&mut shell, "Welcome.md");
    open(&mut shell, LIBRARY);
    assert_eq!(base(&shell).view.as_deref(), Some("Covers"));
    // ⌘⌥→ and ⌘⌥← step through the views, wrapping around.
    shell.dispatch(Action::BaseViewStep { forward: true });
    assert_eq!(base(&shell).view.as_deref(), Some("Reading board"));
    shell.dispatch(Action::BaseViewStep { forward: false });
    shell.dispatch(Action::BaseViewStep { forward: false });
    assert_eq!(base(&shell).view.as_deref(), Some("Recently touched"));
    shell.dispatch(Action::AppPaused);
    drop(shell);
    let mut again = TestShell::new(config(dir.path()));
    again.dispatch(Action::AppStarted);
    assert_eq!(base(&again).view.as_deref(), Some("Recently touched"));
}

/// A cell edits in place with the desktop's rule: invalid text says why and stays, valid text is
/// written; unchanged text and Escape write nothing; a boolean toggles at once.
#[test]
fn cells_edit_in_place() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = books(dir.path());
    let book = vault.join("Book.md");
    let row = || "Book.md".to_owned();
    let cell = |column: &str| Action::BaseCellTapped {
        row: row(),
        column: column.to_owned(),
    };
    let rating = &grid(&shell).groups[0].rows[0].cells[1];
    assert_eq!(rating.label, "rating, 3");
    assert!(rating.editable);
    assert!(
        !grid(&shell).groups[0].rows[0].cells[0].editable,
        "file.name"
    );
    shell.dispatch(cell("rating"));
    let editor = base(&shell).cell.unwrap_or_else(|| panic!("no editor"));
    assert_eq!((editor.text.as_str(), editor.numeric), ("3", true));
    shell.dispatch(Action::BaseCellCancelled);
    assert!(base(&shell).cell.is_none());
    shell.dispatch(cell("rating"));
    shell.dispatch(Action::BaseCellCommitted {
        text: "x".to_owned(),
    });
    assert_eq!(
        base(&shell).cell.and_then(|cell| cell.error).as_deref(),
        Some("Enter a valid number")
    );
    assert!(disk(&book).contains("rating: 3"));
    shell.dispatch(Action::BaseCellCommitted {
        text: "8".to_owned(),
    });
    assert!(base(&shell).cell.is_none());
    assert!(disk(&book).contains("rating: 8"), "{}", disk(&book));
    assert_eq!(grid(&shell).groups[0].rows[0].cells[1].label, "rating, 8");
    shell.dispatch(cell("rating"));
    shell.dispatch(Action::BaseCellCommitted {
        text: "8".to_owned(),
    });
    assert!(
        base(&shell).cell.is_none(),
        "unchanged text closes the editor"
    );
    shell.dispatch(cell("read"));
    assert!(base(&shell).cell.is_none(), "a boolean toggles, no editor");
    assert!(disk(&book).contains("read: true"), "{}", disk(&book));
    // The list edits too.
    select(&mut shell, "Queue");
    shell.dispatch(cell("rating"));
    shell.dispatch(Action::BaseCellCommitted {
        text: "9".to_owned(),
    });
    assert!(disk(&book).contains("rating: 9"));
    // A long press on a row: the file's action sheet (decision 13).
    shell.dispatch(Action::BaseRowLongPressed { path: row() });
    let Some(SheetView::Actions { title, actions, .. }) = sheet(&shell) else {
        panic!("no file sheet: {:?}", sheet(&shell));
    };
    assert_eq!(title.as_deref(), Some("Book.md"));
    assert!(actions.items.iter().any(|item| item.key == "file.rename"));
}

/// A card moves through its sheet; the column it left stays with 0 until the view is left
/// (decision 10); New card creates in the column shown.
#[test]
fn board_cards_move_and_new_cards_are_created() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = sample(dir.path());
    open(&mut shell, LIBRARY);
    select(&mut shell, "Reading board");
    let board = grid(&shell);
    let backlog = board
        .groups
        .iter()
        .find(|group| group.rows.len() == 1)
        .unwrap_or_else(|| panic!("no column of one card"));
    let card = backlog.rows[0].path.clone();
    let from = backlog.key.clone();
    let to = board
        .groups
        .iter()
        .find(|group| group.key != from)
        .map_or_default(|group| group.key.clone());
    shell.dispatch(Action::BaseRowLongPressed { path: card.clone() });
    let Some(SheetView::KanbanMove {
        columns, actions, ..
    }) = sheet(&shell)
    else {
        panic!("no card sheet: {:?}", sheet(&shell));
    };
    assert!(
        columns
            .iter()
            .any(|column| column.key == from && !column.enabled)
    );
    assert!(actions.items.iter().any(|item| item.key == "file.delete"));
    shell.dispatch(Action::KanbanCardMoved {
        row: card.clone(),
        column: to.clone(),
    });
    assert!(sheet(&shell).is_none());
    let moved = grid(&shell);
    let left = moved
        .groups
        .iter()
        .find(|group| group.key == from)
        .unwrap_or_else(|| panic!("the emptied column went"));
    assert_eq!((left.count, left.rows.len()), (0, 0));
    assert!(
        left.title
            .as_deref()
            .is_some_and(|title| title.ends_with("(0)"))
    );
    // Back, by its sheet: the kept column takes it.
    shell.dispatch(Action::KanbanCardMoved {
        row: card.clone(),
        column: from.clone(),
    });
    assert!(
        grid(&shell)
            .groups
            .iter()
            .any(|group| group.key == from && group.count == 1)
    );
    // New card in the column shown.
    shell.dispatch(Action::KanbanColumnShown { column: to.clone() });
    command(&mut shell, CommandId::KanbanNewCard);
    let Some(SheetView::Name { title, .. }) = sheet(&shell) else {
        panic!("no title sheet");
    };
    assert!(title.starts_with("New card in "), "{title}");
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    let created = vault.join("examples/bases/notes/Fresh.md");
    assert!(created.exists());
    let value: String = serde_json::from_str(&to).unwrap_or_default();
    assert!(disk(&created).contains(&format!("status: {value}")));
    assert!(grid(&shell).groups.iter().any(
        |group| group.key == to && group.rows.iter().any(|row| row.path.ends_with("Fresh.md"))
    ));
    // Leaving the view drops the kept columns.
    shell.dispatch(Action::KanbanCardMoved {
        row: card,
        column: to,
    });
    select(&mut shell, "Covers");
    select(&mut shell, "Reading board");
    assert!(!grid(&shell).groups.iter().any(|group| group.key == from));
}

/// Edit definition edits the YAML through the editor, with no Markdown keys; ✓ saves and reads
/// the Base again.
#[test]
fn the_definition_edits_through_the_editor() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = books(dir.path());
    command(&mut shell, CommandId::BaseEditDefinition);
    let Some(DocumentBody::BaseDefinition { editor }) =
        shell.snapshot().document.map(|document| document.body)
    else {
        panic!("not editing the definition");
    };
    assert_eq!(editor.label, "YAML definition");
    assert!(editor.focus);
    let session = shell.editor().unwrap_or_else(|| panic!("no session"));
    assert!(
        session.styles("# a comment\n").is_empty(),
        "no Markdown tint"
    );
    shell.edit(|session| session.keyboard_changed(true));
    let keys: Vec<String> = shell
        .snapshot()
        .keyboard
        .map_or_default(|bar| bar.bar.items.into_iter().map(|item| item.key).collect());
    assert_eq!(keys, ["editor.undo", "editor.redo", "editor.done"]);
    let text = editor.text.replace("name: Books", "name: Shelf");
    let at = u32::try_from(text.encode_utf16().count()).unwrap_or_default();
    shell.edit(|session| {
        session.text_changed(EditorInput {
            text: text.clone(),
            selection: TextRange { start: at, end: at },
            composing: false,
            platform_undo: None,
            paste: false,
        });
    });
    shell.dispatch(Action::EditorKeyboardDone);
    assert!(disk(&vault.join("Library.base")).contains("name: Shelf"));
    let shown = base(&shell);
    assert_eq!(shown.view.as_deref(), Some("Shelf"), "read again");
}

/// A read-only vault offers no edit: no Edit definition, no editable cell, no New card.
#[test]
fn a_read_only_base_offers_no_edit() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = sample(dir.path());
    command(&mut shell, CommandId::VaultSwitch);
    command(&mut shell, CommandId::VaultOpenDocumentation);
    open(&mut shell, LIBRARY);
    select(&mut shell, "Library by status");
    assert_eq!(bar(&shell), ["nav.back", "nav.forward"]);
    assert!(
        grid(&shell)
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .flat_map(|row| &row.cells)
            .all(|cell| !cell.editable)
    );
    select(&mut shell, "Reading board");
    assert!(
        grid(&shell)
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .all(|row| !row.movable)
    );
    command(&mut shell, CommandId::BaseEditDefinition);
    assert!(matches!(
        shell.snapshot().document.map(|document| document.body),
        Some(DocumentBody::Base { .. })
    ));
}

/// A vault of `Board.base` over two notes, read and unread, with the Base's `extra` view lines.
fn board(dir: &Path, base: &str) -> (TestShell, PathBuf) {
    let vault = dir.join("board");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(vault.join("Board.base"), base).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(
        vault.join("Done.md"),
        "---\nread: true\nrating: 4\nreview:\n  owner: Ann\n---\nBody",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(
        vault.join("Todo.md"),
        "---\nread: false\nrating: 2\nreview:\n  owner: Bob\n---\nBody",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = open_folder(dir, &vault);
    open(&mut shell, "Board.base");
    (shell, vault)
}

/// A board grouped by a boolean writes `true` and `false`, not the 1 and 0 the query holds.
#[test]
fn a_boolean_board_writes_booleans() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = board(
        dir.path(),
        "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Board\n    groupBy:\n      property: read\n    order: [file.name, read]\n",
    );
    let columns = grid(&shell).groups;
    let to = columns
        .iter()
        .find(|group| group.rows.iter().any(|row| row.path == "Done.md"))
        .map_or_default(|group| group.key.clone());
    shell.dispatch(Action::KanbanCardMoved {
        row: "Todo.md".to_owned(),
        column: to.clone(),
    });
    let todo = disk(&vault.join("Todo.md"));
    assert!(todo.contains("read: true"), "{todo}");
    shell.dispatch(Action::KanbanColumnShown { column: to });
    command(&mut shell, CommandId::KanbanNewCard);
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    let fresh = disk(&vault.join("Fresh.md"));
    assert!(fresh.contains("read: true"), "{fresh}");
}

/// A board grouped by `note.read` writes `read`, on a move and on a new card alike.
#[test]
fn a_qualified_board_writes_its_property() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = board(
        dir.path(),
        "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Board\n    groupBy:\n      property: note.read\n    order: [file.name, note.read]\n",
    );
    let columns = grid(&shell).groups;
    let to = columns
        .iter()
        .find(|group| group.rows.iter().any(|row| row.path == "Done.md"))
        .map_or_default(|group| group.key.clone());
    shell.dispatch(Action::KanbanCardMoved {
        row: "Todo.md".to_owned(),
        column: to.clone(),
    });
    let todo = disk(&vault.join("Todo.md"));
    assert!(
        todo.contains("read: true") && !todo.contains("note.read"),
        "{todo}"
    );
    shell.dispatch(Action::KanbanColumnShown { column: to });
    command(&mut shell, CommandId::KanbanNewCard);
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    let fresh = disk(&vault.join("Fresh.md"));
    assert!(
        fresh.contains("read: true") && !fresh.contains("note.read"),
        "{fresh}"
    );
}

/// `note.rating` writes `rating`; a nested path cannot be written in place, so it is not offered.
#[test]
fn a_qualified_column_writes_its_property() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, vault) = board(
        dir.path(),
        "filters: 'file.ext == \"md\"'\nviews:\n  - type: table\n    name: Notes\n    order: [file.name, note.rating, note.review.owner]\n",
    );
    let row = grid(&shell).groups[0]
        .rows
        .iter()
        .find(|row| row.path == "Todo.md")
        .cloned()
        .unwrap_or_else(|| panic!("no Todo.md row"));
    assert!(row.cells[1].editable);
    assert!(!row.cells[2].editable, "a nested property");
    shell.dispatch(Action::BaseCellTapped {
        row: "Todo.md".to_owned(),
        column: "note.rating".to_owned(),
    });
    shell.dispatch(Action::BaseCellCommitted {
        text: "5".to_owned(),
    });
    let todo = disk(&vault.join("Todo.md"));
    assert!(
        todo.contains("rating: 5") && !todo.contains("note.rating"),
        "{todo}"
    );
    // A nested cell tapped anyway writes nothing.
    shell.dispatch(Action::BaseCellTapped {
        row: "Todo.md".to_owned(),
        column: "note.review.owner".to_owned(),
    });
    shell.dispatch(Action::BaseCellCommitted {
        text: "Eve".to_owned(),
    });
    let todo = disk(&vault.join("Todo.md"));
    assert!(
        todo.contains("owner: Bob") && !todo.contains("Eve"),
        "{todo}"
    );
}

fn definition_text(shell: &TestShell) -> Option<String> {
    match shell.snapshot().document?.body {
        DocumentBody::BaseDefinition { editor } => Some(editor.text),
        _ => None,
    }
}

fn type_definition(shell: &mut TestShell, text: &str) {
    let at = u32::try_from(text.encode_utf16().count()).unwrap_or_default();
    shell.edit(|session| {
        session.text_changed(EditorInput {
            text: text.to_owned(),
            selection: TextRange { start: at, end: at },
            composing: false,
            platform_undo: None,
            paste: false,
        });
    });
}

/// Edit definition again right after a save, before the Base is read again, starts from what
/// was saved: a second save keeps the first edit.
#[test]
fn the_definition_edited_again_starts_from_what_was_saved() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let vault = dir.path().join("books");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    let file = vault.join("Library.base");
    std::fs::write(
        &file,
        "views:\n  - type: table\n    name: Books\n    order: [file.name]\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "books".to_owned(),
    });
    shell.complete_jobs();
    open(&mut shell, "Library.base");
    shell.complete_jobs();
    command(&mut shell, CommandId::BaseEditDefinition);
    shell.complete_jobs();
    let first = definition_text(&shell)
        .unwrap_or_else(|| panic!("not editing"))
        .replace("name: Books", "name: Shelf");
    type_definition(&mut shell, &first);
    shell.dispatch(Action::EditorKeyboardDone);
    // The save runs; the Base's read after it has not come back yet.
    while let Some(job) = shell.pending_jobs().front() {
        let saving = matches!(job, datalith_native_core::update::Job::SaveNote { .. });
        shell.complete_job();
        if saving {
            break;
        }
    }
    assert!(disk(&file).contains("name: Shelf"));
    command(&mut shell, CommandId::BaseEditDefinition);
    let again = definition_text(&shell).unwrap_or_else(|| panic!("not editing again"));
    assert!(again.contains("name: Shelf"), "{again}");
    type_definition(&mut shell, &format!("{again}# kept\n"));
    shell.dispatch(Action::EditorKeyboardDone);
    shell.complete_jobs();
    let saved = disk(&file);
    assert!(
        saved.contains("name: Shelf") && saved.contains("# kept"),
        "{saved}"
    );
}

/// A definition whose save failed is in a draft: the Base opens in definition editing with it,
/// as a note does, and saves it.
#[test]
fn a_definition_draft_is_restored_when_the_base_opens() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let vault = dir.path().join("books");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let file = vault.join("Library.base");
    let saved = "views:\n  - type: table\n    name: Books\n    order: [file.name]\n";
    std::fs::write(&file, saved).unwrap_or_else(|error| panic!("{error}"));
    let typed = saved.replace("name: Books", "name: Shelf");
    let mut edit = datalith_vault::draft::Edit::open_in(
        &dir.path().join("data/drafts"),
        &file,
        saved.to_owned(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    edit.stage(&typed).unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = open_folder(dir.path(), &vault);
    open(&mut shell, "Library.base");
    assert_eq!(definition_text(&shell).as_deref(), Some(typed.as_str()));
    assert_eq!(disk(&file), typed, "the draft saves at once");
}
