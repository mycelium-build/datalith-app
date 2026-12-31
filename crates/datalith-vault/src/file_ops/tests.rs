use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};

use super::trash::{DELETED_RETENTION, deleted_dir, purge_deleted};
use super::*;

fn temp_vault(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("datalith-{name}-{:032x}", rand::random::<u128>()));
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn deleted_files_and_folders_can_be_restored() {
    let root = temp_vault("delete-restore");
    let note = root.join("Note.md");
    fs::write(&note, "hello").unwrap();
    let folder = root.join("Folder");
    fs::create_dir_all(folder.join("Inner")).unwrap();
    fs::write(folder.join("Inner/Child.md"), "child").unwrap();

    let deleted_note = delete(&root, &note).unwrap();
    let deleted_folder = delete(&root, &folder).unwrap();
    assert!(!note.exists());
    assert!(!folder.exists());

    restore(&deleted_note).unwrap();
    restore(&deleted_folder).unwrap();
    assert_eq!(fs::read_to_string(&note).unwrap(), "hello");
    assert_eq!(
        fs::read_to_string(folder.join("Inner/Child.md")).unwrap(),
        "child"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn folder_operations_keep_hidden_children_but_reject_hidden_targets() {
    let root = temp_vault("hidden");
    let folder = root.join("Folder");
    let moved = root.join("Moved");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".DS_Store"), "metadata").unwrap();
    let catalog =
        VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    assert!(create(&folder, ".note.md", "").is_err());
    assert!(rename(&catalog, &folder, &root.join(".hidden")).is_err());
    assert!(delete(&root, &folder.join(".DS_Store")).is_err());
    let copy = duplicate(&folder).unwrap();
    rename(&catalog, &folder, &moved).unwrap();
    restore(&delete(&root, &moved).unwrap()).unwrap();
    for dir in [copy, moved] {
        assert_eq!(
            fs::read_to_string(dir.join(".DS_Store")).unwrap(),
            "metadata"
        );
    }
    drop(catalog);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn restore_never_overwrites_a_new_item_at_the_same_path() {
    let root = temp_vault("delete-conflict");
    let note = root.join("Note.md");
    fs::write(&note, "old").unwrap();
    let deleted = delete(&root, &note).unwrap();
    fs::write(&note, "new").unwrap();
    assert!(restore(&deleted).is_err());
    assert_eq!(fs::read_to_string(&note).unwrap(), "new");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn purge_removes_only_expired_deleted_items() {
    let root = temp_vault("delete-purge");
    let directory = deleted_dir(&root).unwrap();
    fs::create_dir_all(&directory).unwrap();
    let expired = directory.join("0-0000000000000000");
    let unnamed = directory.join("unexpected");
    fs::write(&expired, "").unwrap();
    fs::create_dir_all(&unnamed).unwrap();
    fs::write(root.join("Note.md"), "").unwrap();
    let recent = delete(&root, &root.join("Note.md")).unwrap();

    purge_deleted(&directory, DELETED_RETENTION);
    assert!(!expired.exists());
    assert!(!unnamed.exists());
    restore(&recent).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn immutable_vault_rejects_every_file_mutation() {
    let root = crate::testing::DOCUMENTATION.root();
    let note = root.join("Welcome.md");
    let original = source::read(&note).unwrap();
    let personal = std::env::temp_dir().join(format!(
        "datalith-read-only-{:032x}",
        rand::random::<u128>()
    ));
    fs::create_dir_all(&personal).unwrap();
    let catalog = VaultCatalog::open(&personal, RegisteredFileTypes::new([])).unwrap();
    assert!(create(&root, "New Note.md", "").is_err());
    assert!(create_folder(&root).is_err());
    assert!(update(&note, "changed").is_err());
    assert!(write_atomic(&note, b"changed").is_err());
    assert!(delete(&root, &note).is_err());
    assert!(duplicate(&note).is_err());
    assert!(rename(&catalog, &note, &root.join("Renamed.md")).is_err());
    let personal_note = personal.join("Personal.md");
    fs::write(&personal_note, "personal").unwrap();
    assert!(rename(&catalog, &personal_note, &root.join("Personal.md")).is_err());
    assert!(personal_note.is_file());
    assert_eq!(source::read(&note).unwrap(), original);
    assert!(!root.exists());
    drop(catalog);
    fs::remove_dir_all(personal).unwrap();
}

#[test]
fn rename_rewrites_catalogued_backlinks_without_writing_catalog_state() {
    let root =
        std::env::temp_dir().join(format!("datalith-file-ops-rename-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let note = root.join("Note.md");
    let renamed = root.join("Renamed.md");
    let source = root.join("Source.md");
    fs::write(&note, "target").unwrap();
    fs::write(&source, "before [[Note#Heading|label]] after").unwrap();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let result = rename(&catalog, &note, &renamed).unwrap();

    assert!(!note.exists());
    assert!(renamed.exists());
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "before [[Renamed#Heading|label]] after"
    );
    assert_eq!(result.total_sources, 1);
    assert_eq!(result.updated_sources, 1);
    drop(catalog);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn rename_rewrites_backlinks_inside_a_renamed_folder() {
    let root = std::env::temp_dir().join(format!(
        "datalith-file-ops-folder-rename-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let old_folder = root.join("Old");
    let new_folder = root.join("New");
    fs::create_dir_all(&old_folder).unwrap();
    fs::write(old_folder.join("Target.md"), "target").unwrap();
    fs::write(old_folder.join("Source.md"), "[[Old/Target]]").unwrap();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let result = rename(&catalog, &old_folder, &new_folder).unwrap();

    assert!(!old_folder.exists());
    assert_eq!(
        fs::read_to_string(new_folder.join("Source.md")).unwrap(),
        "[[New/Target]]"
    );
    assert_eq!(result.total_sources, 1);
    assert_eq!(result.updated_sources, 1);
    drop(catalog);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn failed_rename_does_not_rewrite_backlinks() {
    let root = std::env::temp_dir().join(format!(
        "datalith-file-ops-failed-rename-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let note = root.join("Note.md");
    let source = root.join("Source.md");
    fs::write(&note, "target").unwrap();
    fs::write(&source, "[[Note]]").unwrap();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let result = rename(
        &catalog,
        &note,
        &root.join("missing-directory").join("Renamed.md"),
    );

    assert!(result.is_err());
    assert!(note.exists());
    assert_eq!(fs::read_to_string(source).unwrap(), "[[Note]]");
    drop(catalog);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn create_avoids_existing_names() {
    let root = temp_vault("create-name");
    let original = root.join("Note.md");
    fs::write(&original, "Keep this note").unwrap();
    fs::write(root.join("Note 1.md"), "").unwrap();

    let path = create(&root, "Note.md", "").unwrap();

    assert_eq!(path, root.join("Note 2.md"));
    assert_eq!(fs::read_to_string(path).unwrap(), "");
    assert_eq!(fs::read_to_string(original).unwrap(), "Keep this note");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn create_writes_the_requested_filename_and_content() {
    let root = temp_vault("create-base");
    let path = create(&root, "Meeting.base", NEW_BASE_CONTENT).unwrap();
    assert_eq!(path, root.join("Meeting.base"));
    assert_eq!(fs::read_to_string(path).unwrap(), NEW_BASE_CONTENT);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_edit_updates_one_key_and_preserves_body() {
    let root = temp_vault("frontmatter-update");
    let note = root.join("Note.md");
    fs::write(
        &note,
        "---\ntitle: Old\nstatus: open\n---\n\n# Hello\n\nBody — unicode ✓\n",
    )
    .unwrap();

    update_frontmatter(&note, "status", Some(&serde_json::json!("done"))).unwrap();

    let result = fs::read_to_string(&note).unwrap();
    assert!(result.contains("title: Old"));
    assert!(result.contains("status: done"));
    assert!(result.contains("# Hello"));
    assert!(result.contains("Body — unicode ✓"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_delete_removes_the_key_and_last_key_removes_the_block() {
    let root = temp_vault("frontmatter-delete");
    let note = root.join("Note.md");
    fs::write(&note, "---\ntitle: Only\n---\n\nBody\n").unwrap();

    update_frontmatter(&note, "title", None).unwrap();

    let result = fs::read_to_string(&note).unwrap();
    assert!(!result.starts_with("---"));
    assert!(result.contains("Body"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_set_adds_a_block_to_a_note_without_one() {
    let root = temp_vault("frontmatter-add");
    let note = root.join("Note.md");
    fs::write(&note, "# No frontmatter\nBody\n").unwrap();

    update_frontmatter(&note, "status", Some(&serde_json::json!("new"))).unwrap();

    let result = fs::read_to_string(&note).unwrap();
    assert!(result.starts_with("---\n"));
    assert!(result.contains("Body"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_unclosed_separator_is_treated_as_no_frontmatter() {
    let root = temp_vault("frontmatter-unclosed");
    let note = root.join("Note.md");
    fs::write(&note, "---\nthis never closes\n").unwrap();

    update_frontmatter(&note, "status", Some(&serde_json::json!("new"))).unwrap();

    let result = fs::read_to_string(&note).unwrap();
    assert!(result.contains("status: new"));
    assert!(result.contains("this never closes"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_invalid_yaml_fails_without_touching_the_file() {
    let root = temp_vault("frontmatter-invalid");
    let note = root.join("Note.md");
    let original = "---\n: bad: [\n---\n\nBody\n";
    fs::write(&note, original).unwrap();

    let result = update_frontmatter(&note, "status", Some(&serde_json::json!("x")));
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&note).unwrap(), original);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontmatter_large_body_is_preserved_byte_for_byte() {
    let root = temp_vault("frontmatter-large");
    let note = root.join("Note.md");
    let mut original = String::from("---\ntitle: T\n---\n\n");
    for i in 0..5000 {
        writeln!(original, "line {i} — some body text ✓").unwrap();
    }
    fs::write(&note, &original).unwrap();

    update_frontmatter(&note, "title", Some(&serde_json::json!("Renamed"))).unwrap();

    let result = fs::read_to_string(&note).unwrap();
    assert!(result.contains("title: Renamed"));
    assert!(result.contains("line 4999"));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn write_atomic_preserves_permissions_and_follows_symlinks() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let root = temp_vault("write-atomic");
    let target = root.join("secret.toml");
    fs::write(&target, "old").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

    let link = root.join("link.toml");
    symlink(&target, &link).unwrap();

    write_atomic(&link, b"new").unwrap();

    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "new");
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::remove_dir_all(root).unwrap();
}
