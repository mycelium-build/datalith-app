pub mod actions;
pub mod ai;
pub mod assets;
pub mod deeplink;
#[cfg(all(target_os = "macos", datalith_dev))]
pub mod dock_icon;
pub mod docs;
pub mod fonts;
mod http;
pub mod keymap;
mod machine;
pub mod menus;
pub mod preferences;
pub mod settings;
mod state;
pub mod system;
pub mod themes;
pub mod update;
pub mod vectors;
pub mod version;
pub mod workspace;

use std::path::PathBuf;

pub use state::AppState;

pub fn init(cx: &mut gpui_kit::App) {
    gpui_kit::init(cx);
    cx.set_http_client(std::sync::Arc::new(http::UreqHttpClient::new()));
    update::init(cx);
}

pub fn data_dir() -> PathBuf {
    crate::channel::app_data_dir(crate::channel::Channel::current())
}
