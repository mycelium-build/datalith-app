use gpui_kit::component::GlobalState;
use gpui_kit::{App, Menu, MenuItem};

use crate::app::actions::{OpenAbout, OpenDocumentation, OpenSettings, OpenShortcuts, OpenThemes};

use super::actions::{
    CloseTab, CopyPath, Delete, Duplicate, FocusSidebar, GoBack, GoForward, NewBase, NewFile,
    NewFolder, NewTab, NewTodoList, NextTab, OpenInExplorer, OpenVault, PreviousTab, Quit, Rename,
    SortInbox, ToggleQuickSwitcher, ToggleSearch, ToggleTheme,
};

#[cfg(target_os = "macos")]
mod native;
#[cfg(target_os = "macos")]
pub use native::register_native_menu_action;

pub fn install(cx: &mut App) {
    let menus = definitions(cx).map(|(_, menu)| menu);
    #[cfg(target_os = "macos")]
    let menus = menus.map(|menu| native::scope_shortcuts(menu, &cx.key_bindings().borrow()));
    cx.set_menus(menus);

    if let Some(menus) = cx.get_menus() {
        GlobalState::global_mut(cx).set_app_menus(menus);
    }
}

/// Stable identities shared by the native menus and the collapsible title bar.
pub fn definitions(cx: &App) -> [(&'static str, Menu); 4] {
    [
        ("application-menu", application_menu(cx)),
        ("file-menu", file_menu()),
        ("navigate-menu", navigate_menu()),
        ("help-menu", help_menu()),
    ]
}

fn application_menu(cx: &App) -> Menu {
    let mut items = vec![MenuItem::action(
        format!(
            "About {}",
            crate::channel::Channel::current().product_name()
        ),
        OpenAbout,
    )];
    if super::update::Updater::get(cx).is_some() {
        items.push(MenuItem::action(
            "Check for updates",
            super::actions::CheckForUpdates,
        ));
    }
    items.extend([
        MenuItem::separator(),
        MenuItem::action("Settings", OpenSettings),
        MenuItem::action("Theme", OpenThemes),
        MenuItem::action("Shortcuts", OpenShortcuts),
        MenuItem::separator(),
        MenuItem::action(
            format!("Quit {}", crate::channel::Channel::current().product_name()),
            Quit,
        ),
    ]);
    Menu::new(crate::channel::Channel::current().product_name()).items(items)
}

fn file_menu() -> Menu {
    Menu::new("File").items([
        MenuItem::action("New Note", NewFile),
        MenuItem::action("New Todo List", NewTodoList),
        MenuItem::action("New Base", NewBase),
        MenuItem::action("New Folder", NewFolder),
        MenuItem::separator(),
        MenuItem::action("Rename", Rename),
        MenuItem::action("Delete", Delete),
        MenuItem::action("Duplicate", Duplicate),
        MenuItem::separator(),
        MenuItem::action("Sort Inbox Notes", SortInbox),
        MenuItem::separator(),
        MenuItem::action("Open in Explorer", OpenInExplorer),
        MenuItem::action("Copy Path", CopyPath),
    ])
}

fn navigate_menu() -> Menu {
    Menu::new("Navigate").items([
        MenuItem::action("Open Vault", OpenVault),
        MenuItem::separator(),
        MenuItem::action("Search Files", ToggleSearch),
        MenuItem::action("Quick Switcher", ToggleQuickSwitcher),
        MenuItem::action("Focus Sidebar", FocusSidebar),
        MenuItem::separator(),
        MenuItem::action("New Tab", NewTab),
        MenuItem::action("Close Tab", CloseTab),
        MenuItem::action("Next Tab", NextTab),
        MenuItem::action("Previous Tab", PreviousTab),
        MenuItem::action("Go Back", GoBack),
        MenuItem::action("Go Forward", GoForward),
        MenuItem::separator(),
        MenuItem::action("Toggle Dark Mode", ToggleTheme),
    ])
}

fn help_menu() -> Menu {
    Menu::new("Help").items([MenuItem::action(
        "Datalith Documentation",
        OpenDocumentation,
    )])
}
