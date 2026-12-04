pub mod actions;
pub mod ai;
pub mod assets;
pub mod deeplink;
#[cfg(all(target_os = "macos", datalith_dev))]
pub mod dock_icon;
pub mod docs;
pub mod fonts;
pub mod keymap;
mod machine;
pub mod menus;
pub mod preferences;
pub mod settings;
mod state;
pub mod system;
pub mod themes;
pub mod update;
pub mod version;
pub mod workspace;

use std::path::PathBuf;

use crate::channel::ChannelPaths as _;

pub use state::AppState;

pub fn init(cx: &mut gpui_kit::App) {
    gpui_kit::init(cx);
    cx.set_http_client(std::sync::Arc::new(reqwest_client::ReqwestClient::new()));
    update::init(cx);
}

pub fn data_dir() -> PathBuf {
    crate::channel::Channel::current().app_data_dir()
}
