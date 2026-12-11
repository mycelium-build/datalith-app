use std::path::PathBuf;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Root, TitleBar};
use gpui_kit::{
    App, AppContext, BorrowAppContext, Bounds, Entity, Window, WindowBounds, WindowDecorations,
    WindowOptions, point, px, size,
};

use crate::app::{AppState, settings};
use crate::ui::DatalithView;

/// macOS keeps the app running after the red button closes its only window;
/// a click on the Dock icon then brings a fresh window back on the last chest.
pub fn reopen(cx: &mut App) {
    if !cx.windows().is_empty() {
        return;
    }
    let settings = settings::snapshot();
    let first_startup = !settings.onboarding_complete;
    let root = settings
        .last_chest
        .or_else(|| first_startup.then(crate::app::docs::docs_chest_path));
    open_initial(cx, first_startup, root, Vec::new());
}

pub fn open_initial(
    cx: &App,
    first_startup: bool,
    initial_chest: Option<PathBuf>,
    pending_notifications: Vec<Notification>,
) {
    cx.spawn(async move |cx| {
        let options = WindowOptions {
            app_id: Some(crate::channel::Channel::current().stem().into()),
            window_bounds: Some(WindowBounds::Maximized(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(1440.0), px(900.0)),
            ))),
            window_min_size: Some(size(px(800.0), px(480.0))),
            window_decorations: Some(WindowDecorations::Client),
            ..TitleBar::window_options()
        };
        // The builder must be 'static: open_window runs it once the platform window exists.
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(crate::channel::Channel::current().product_name());
            let view = create_initial_view(
                first_startup,
                initial_chest,
                pending_notifications,
                window,
                cx,
            );
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(error) = opened.await {
            eprintln!("Failed to open window: {error}");
        }
    })
    .detach();
}

fn create_initial_view(
    first_startup: bool,
    initial_chest: Option<PathBuf>,
    pending_notifications: Vec<Notification>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<DatalithView> {
    let view = cx.new(|cx| DatalithView::new(first_startup, pending_notifications, window, cx));
    cx.update_global(|state: &mut AppState, _| state.view = Some(view.clone()));
    view.update(cx, |view, cx| {
        view.restore_initial_workspace(initial_chest, first_startup, window, cx);
    });
    let closing_view = view.downgrade();
    let window_id = window.window_handle().window_id();
    // Client-side title-bar controls remove the window directly, bypassing should-close.
    cx.on_window_closed(move |cx, closed_id| {
        if closed_id != window_id {
            return;
        }
        if let Some(view) = closing_view.upgrade()
            && let Err(error) = view.read(cx).save_workspace(cx)
        {
            eprintln!("Failed to save workspace when closing window: {error:#}");
        }
        // Drop the windowless view so a Dock reopen starts from the saved workspace.
        cx.update_global(|state: &mut AppState, _| {
            if state.view.as_ref().map(Entity::downgrade) == Some(closing_view.clone()) {
                state.view = None;
            }
        });
    })
    .detach();
    let quitting_view = view.downgrade();
    cx.on_app_quit(move |cx| {
        if let Some(view) = quitting_view.upgrade()
            && let Err(error) = view.read(cx).save_workspace(cx)
        {
            eprintln!("Failed to save workspace when quitting: {error:#}");
        }
        async {}
    })
    .detach();
    view
}
