use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Focusable, Window};

use super::ThemeEditor;
use super::state::{RenameSession, RenameTarget};
use crate::app::themes::{self, ThemeLibrary};

impl ThemeEditor {
    /// Buttons keep focus where it is, so an open name field never blurs
    /// when another control is clicked; commit it explicitly instead.
    pub(super) fn finish_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.rename.as_ref().map(|session| session.target) {
            self.commit_rename(target, window, cx);
        }
    }

    fn start_rename(
        &mut self,
        target: RenameTarget,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_rename(window, cx);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                move |this, _, event, window, cx| match event {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        this.commit_rename(target, window, cx);
                    }
                    InputEvent::Focus => {}
                },
            );
        self.rename = Some(RenameSession {
            target,
            input: input.clone(),
            _subscription: subscription,
        });
        self.error = None;
        input.focus_handle(cx).focus(window, cx);
        window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
        cx.notify();
    }

    pub(super) fn start_family_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = cx
            .global::<ThemeLibrary>()
            .family(self.family_id)
            .map(|family| family.name().to_owned())
        else {
            return;
        };
        self.start_rename(RenameTarget::Family, name, window, cx);
    }

    pub(super) fn start_variant_rename(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(id, window, cx);
        let Some(name) = cx
            .global::<ThemeLibrary>()
            .family(self.family_id)
            .and_then(|family| family.suffix(id))
            .map(str::to_owned)
        else {
            return;
        };
        self.start_rename(RenameTarget::Variant(id), name, window, cx);
    }

    fn commit_rename(&mut self, target: RenameTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self
            .rename
            .as_ref()
            .filter(|session| session.target == target)
        else {
            return;
        };
        let value = session.input.read(cx).value().to_string();
        let result = match target {
            RenameTarget::Family => cx
                .global_mut::<ThemeLibrary>()
                .rename_family(self.family_id, &value),
            RenameTarget::Variant(id) => cx.global_mut::<ThemeLibrary>().rename_variant(id, &value),
        };
        match result {
            Ok(()) => {
                self.rename = None;
                self.error = None;
                themes::refresh_current(cx);
                self.refresh_variants(window, cx);
                self.focus.focus(window, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(super) fn add_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let library = cx.global_mut::<ThemeLibrary>();
        let Some(family) = library.family(self.family_id) else {
            crate::ui::settings::theme::close_deleted_editor(self.family_id, window, cx);
            return;
        };
        let first = (family.variants().len() == 1).then_some("Variant 1");
        let suffix = if first.is_some() {
            Ok("Variant 2".to_owned())
        } else {
            library.next_suffix(self.family_id)
        };
        let result = suffix
            .and_then(|suffix| library.add_variant(self.family_id, self.edited, &suffix, first));
        match result {
            Ok(id) => {
                self.refresh_variants(window, cx);
                themes::refresh_current(cx);
                self.start_variant_rename(id, window, cx);
                ThemeLibrary::schedule_save(self.family_id, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(super) fn change_variant_mode(
        &mut self,
        id: u64,
        mode: gpui_kit::component::ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(id, window, cx);
        match cx.global_mut::<ThemeLibrary>().change_mode(id, mode) {
            Ok(()) => {
                self.refresh_preview(cx);
                self.refresh_inherited_colors(window, cx);
                self.refresh_color_list(cx);
                ThemeLibrary::schedule_save(self.family_id, cx);
                themes::refresh_current(cx);
                cx.notify();
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    pub(super) fn remove_variant(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        match cx.global_mut::<ThemeLibrary>().remove_variant(id) {
            Ok(deleted) => {
                self.refresh_variants(window, cx);
                themes::refresh_current(cx);
                crate::ui::settings::theme::show_undo(self.family_id, deleted, window, cx);
                cx.notify();
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    pub(crate) fn refresh_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_variants(false, window, cx);
    }

    pub(crate) fn reload_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_variants(true, window, cx);
    }

    fn sync_variants(&mut self, reload: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_variant_appearances(cx);
        let Some(family) = cx.global::<ThemeLibrary>().family(self.family_id) else {
            return;
        };
        let Some(variant) = family
            .variants()
            .iter()
            .find(|variant| variant.id() == self.edited)
            .or_else(|| family.variants().first())
        else {
            return;
        };
        if reload || variant.id() != self.edited {
            let id = variant.id();
            let document = variant.document().clone();
            self.apply_variant(id, &document, window, cx);
        } else {
            self.refresh_preview(cx);
            self.refresh_color_list(cx);
            cx.notify();
        }
    }
}
