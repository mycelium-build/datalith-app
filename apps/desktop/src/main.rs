#![deny(warnings)]
#![recursion_limit = "256"]
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

mod app;
mod channel;
mod server;
mod ui;
use datalith_vault as vault;

/// Inside an `AppImage`, a link named `*-cli` to the `AppImage` runs the bundled CLI.
#[cfg(target_os = "linux")]
fn run_appimage_cli() {
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;

    let (Some(appdir), Some(argv0)) = (std::env::var_os("APPDIR"), std::env::var_os("ARGV0"))
    else {
        return;
    };
    let linked_as_cli = Path::new(&argv0)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with("-cli"));
    if !linked_as_cli {
        return;
    }
    let error = std::process::Command::new(Path::new(&appdir).join("usr/bin/datalith-cli"))
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("datalith: failed to run the bundled CLI: {error}");
    std::process::exit(1);
}

fn main() {
    #[cfg(target_os = "linux")]
    run_appimage_cli();
    let channel = channel::Channel::current();
    if std::env::args().any(|arg| arg == "--print-build-identity") {
        println!("{}", app::version::build_identity());
        return;
    }
    app::docs::init_environment();
    let application = gpui_kit::application().with_assets(app::assets::DatalithAssets);
    application.on_open_urls(app::deeplink::capture);
    application.on_reopen(ui::window::reopen);
    application.run(move |cx| {
        cx.set_app_identity(channel.identifier(), channel.product_name());
        #[cfg(all(target_os = "macos", datalith_dev))]
        app::dock_icon::install();
        app::init(cx);
        let mut pending_notifications = app::fonts::load_embedded_fonts(cx);
        app::fonts::FontCatalog::init(cx);
        pending_notifications.extend(app::themes::ThemeLibrary::init(cx));

        cx.set_global(app::AppState::default());
        app::actions::register(cx);
        #[cfg(target_os = "macos")]
        app::menus::register_native_menu_action(cx);
        ui::bind_keys(cx);
        app::keymap::register(cx);
        app::menus::install(cx);

        let settings = app::settings::snapshot();
        let first_startup = !settings.onboarding_complete;
        let root = settings
            .last_vault
            .or_else(|| first_startup.then(app::docs::docs_vault_path));

        app::deeplink::start(cx);
        if let Err(error) = server::sync() {
            eprintln!("Failed to start Local Server: {error}");
            let server_settings = app::settings::snapshot().server;
            pending_notifications.push(ui::notifications::server_start_failed(
                server_settings.port(),
                &error,
            ));
        }

        ui::window::open_initial(cx, first_startup, root, pending_notifications);
    });
}
