use gpui_kit::{Action, KeyBindingContextPredicate, Keymap, Menu, MenuItem};

use crate::app::keymap::WORKSPACE_CONTEXT;

/// `AppKit` installs a key equivalent for a menu action even when its GPUI
/// binding only applies to part of the window. Give explicit menu clicks
/// their own unbound action and let GPUI evaluate the original shortcut.
#[derive(Action)]
#[action(namespace = datalith, no_json, no_register)]
struct NativeMenuClick(Box<dyn Action>);

impl Clone for NativeMenuClick {
    fn clone(&self) -> Self {
        Self(self.0.boxed_clone())
    }
}

impl PartialEq for NativeMenuClick {
    fn eq(&self, other: &Self) -> bool {
        self.0.partial_eq(other.0.as_ref())
    }
}

#[cfg(target_os = "macos")]
pub fn register_native_menu_action(cx: &mut gpui_kit::App) {
    cx.on_action(|click: &NativeMenuClick, cx| {
        let action = click.0.boxed_clone();
        cx.defer(move |cx| cx.dispatch_action(action.as_ref()));
    });
}

pub(super) fn scope_shortcuts(mut menu: Menu, keymap: &Keymap) -> Menu {
    for item in &mut menu.items {
        let MenuItem::Action { action, .. } = item else {
            continue;
        };
        let scoped = keymap.bindings_for_action(action.as_ref()).any(|binding| {
            binding.predicate().is_some_and(|predicate| {
                !matches!(predicate.as_ref(), KeyBindingContextPredicate::Identifier(id) if id == WORKSPACE_CONTEXT)
            })
        });
        if scoped {
            *action = Box::new(NativeMenuClick(action.boxed_clone()));
        }
    }
    menu
}
