use std::{fs, process::Command, time::Duration};

use anyhow::ensure;
use datalith_core::{channel::Channel, file_types::registered_file_types};
use datalith_vault::{VaultCatalog, environment};

#[test]
fn a_command_leaves_a_vault_open_in_another_process_untouched() -> anyhow::Result<()> {
    environment::init(environment::VaultEnvironment {
        channel_directory: Channel::current().vault_directory(),
        ..datalith_vault::testing::environment()
    });
    let root = std::env::temp_dir().join(format!("datalith-busy-{:032x}", rand::random::<u128>()));
    fs::create_dir(&root)?;
    let catalog = VaultCatalog::open(&root, registered_file_types())?;
    catalog.wait_until_ready(Duration::from_secs(10));
    let database = environment::vault_dir(&root)?.join("catalog.db");
    let created = fs::metadata(&database)?.created()?;

    let output = Command::new(env!("CARGO_BIN_EXE_datalith"))
        .args(["vectors", "list", "--root"])
        .arg(&root)
        .output()?;

    let message = String::from_utf8(output.stderr)?;
    ensure!(output.status.code() == Some(1), "{message}");
    ensure!(
        message.contains("The vault database is in use"),
        "{message}"
    );
    ensure!(
        fs::metadata(&database)?.created()? == created,
        "Catalog replaced"
    );
    drop(catalog);
    fs::remove_dir_all(root)?;
    Ok(())
}
