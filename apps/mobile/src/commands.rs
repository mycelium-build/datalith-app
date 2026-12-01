//! Native hosts send semantic events to the GPUI window. An incoming URL can
//! arrive before the first window is attached on a cold start.
//!
//! Rust asks the hosts for what they draw natively: a sheet
//! (see `workspace::sheet`), the toast, a haptic, a copy to the clipboard.
use crate::workspace::Workspace;
use crate::workspace::sheet::{self, Haptic, Sheet, Toast};
use gpui_kit::{Entity, Window};
use std::sync::LazyLock;

#[cfg_attr(
    not(any(target_os = "ios", target_os = "android")),
    expect(dead_code, reason = "Events originate in the native mobile hosts")
)]
enum Event {
    Link(String),
    Theme(anyhow::Result<String>),
    /// Something was done with the sheet of this id.
    Sheet(u64, sheet::Event),
    /// The action of the toast of this id was tapped.
    Toast(u64),
    /// The font size setting changed. iOS has its own `text-size` host event.
    #[cfg(target_os = "android")]
    TextSize,
    /// Whether the person turned animations off. iOS has its own
    /// `reduce-motion` host event.
    #[cfg(target_os = "android")]
    ReduceMotion(bool),
}
static EVENTS: LazyLock<(async_channel::Sender<Event>, async_channel::Receiver<Event>)> =
    LazyLock::new(async_channel::unbounded);
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn link(url: String) {
    let _ = EVENTS.0.try_send(Event::Link(url));
}
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn theme_picked(result: anyhow::Result<String>) {
    let _ = EVENTS.0.try_send(Event::Theme(result));
}

/// A host reports what was done with a sheet: see [`sheet::Event::parse`].
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn sheet_event(id: u64, kind: &str, index: i32, text: String) {
    if let Some(event) = sheet::Event::parse(kind, index, text) {
        let _ = EVENTS.0.try_send(Event::Sheet(id, event));
    }
}
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn toast_action(id: u64) {
    let _ = EVENTS.0.try_send(Event::Toast(id));
}
#[cfg(target_os = "android")]
pub fn text_size_changed() {
    let _ = EVENTS.0.try_send(Event::TextSize);
}
#[cfg(target_os = "android")]
pub fn reduce_motion(reduce: bool) {
    let _ = EVENTS.0.try_send(Event::ReduceMotion(reduce));
}

pub fn attach(view: &Entity<Workspace>, w: &Window, cx: &gpui_kit::App) {
    let view = view.downgrade();
    w.spawn(cx, async move |cx| {
        while let Ok(event) = EVENTS.1.recv().await {
            if view
                .update_in(cx, |state, w, cx| match event {
                    Event::Theme(result) => state.import_theme(result, cx),
                    Event::Link(url) => state.open_link(&url, w, cx),
                    Event::Sheet(id, event) => state.sheet_answered(id, event, w, cx),
                    Event::Toast(id) => state.toast_answered(id, w, cx),
                    #[cfg(target_os = "android")]
                    Event::TextSize => Workspace::system_text_size_changed(cx),
                    #[cfg(target_os = "android")]
                    Event::ReduceMotion(reduce) => cx.set_reduce_motion(reduce),
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

#[cfg(target_os = "ios")]
#[allow(
    clippy::unnecessary_wraps,
    reason = "The same signatures as the other hosts, which can fail"
)]
mod host {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn datalith_pick_theme();
        fn datalith_sheet_present(json: *const c_char);
        fn datalith_sheet_update(json: *const c_char);
        fn datalith_sheet_close();
        fn datalith_toast(json: *const c_char);
        fn datalith_haptic(kind: i32);
        fn datalith_copy_text(text: *const c_char);
    }

    pub fn pick_theme() -> anyhow::Result<()> {
        unsafe {
            datalith_pick_theme();
        }
        Ok(())
    }

    #[unsafe(no_mangle)]
    extern "C" fn datalith_theme_picked(json: *const c_char, error: *const c_char) {
        let result = if !error.is_null() {
            Err(anyhow::anyhow!(
                "{}",
                unsafe { CStr::from_ptr(error) }.to_string_lossy()
            ))
        } else if !json.is_null() {
            Ok(unsafe { CStr::from_ptr(json) }
                .to_string_lossy()
                .into_owned())
        } else {
            return;
        };
        super::theme_picked(result);
    }

    pub fn present(json: &str) -> anyhow::Result<()> {
        let json = CString::new(json)?;
        unsafe { datalith_sheet_present(json.as_ptr()) };
        Ok(())
    }
    pub fn update(json: &str) -> anyhow::Result<()> {
        let json = CString::new(json)?;
        unsafe { datalith_sheet_update(json.as_ptr()) };
        Ok(())
    }
    pub fn close() -> anyhow::Result<()> {
        unsafe { datalith_sheet_close() };
        Ok(())
    }
    pub fn toast(json: &str) -> anyhow::Result<()> {
        let json = CString::new(json)?;
        unsafe { datalith_toast(json.as_ptr()) };
        Ok(())
    }
    pub fn haptic(kind: i32) -> anyhow::Result<()> {
        unsafe { datalith_haptic(kind) };
        Ok(())
    }
    pub fn copy_text(text: &str) -> anyhow::Result<()> {
        let text = CString::new(text)?;
        unsafe { datalith_copy_text(text.as_ptr()) };
        Ok(())
    }

    /// `kind` is `row`, `remove`, `submit` or `dismiss`; `text` is what was
    /// submitted, or null.
    #[unsafe(no_mangle)]
    extern "C" fn datalith_sheet_event(
        id: u64,
        kind: *const c_char,
        index: i32,
        text: *const c_char,
    ) {
        if kind.is_null() {
            return;
        }
        let kind = unsafe { CStr::from_ptr(kind) }.to_string_lossy();
        let text = if text.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        };
        super::sheet_event(id, &kind, index, text);
    }
    #[unsafe(no_mangle)]
    extern "C" fn datalith_toast_action(id: u64) {
        super::toast_action(id);
    }
}

#[cfg(target_os = "android")]
mod host {
    use crate::android_folder::call_activity;

    pub fn pick_theme() -> anyhow::Result<()> {
        call_activity("chooseTheme", None)
    }

    pub fn present(json: &str) -> anyhow::Result<()> {
        call_activity("presentSheet", Some(json))
    }
    pub fn update(json: &str) -> anyhow::Result<()> {
        call_activity("updateSheet", Some(json))
    }
    pub fn close() -> anyhow::Result<()> {
        call_activity("closeSheet", None)
    }
    pub fn toast(json: &str) -> anyhow::Result<()> {
        call_activity("showToast", Some(json))
    }
    pub fn haptic(kind: i32) -> anyhow::Result<()> {
        crate::android_folder::haptic(kind)
    }
    pub fn copy_text(text: &str) -> anyhow::Result<()> {
        call_activity("copyText", Some(text))
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod host {
    fn missing() -> anyhow::Result<()> {
        anyhow::bail!("A mobile host is required")
    }
    pub fn pick_theme() -> anyhow::Result<()> {
        missing()
    }
    pub fn present(_: &str) -> anyhow::Result<()> {
        missing()
    }
    pub fn update(_: &str) -> anyhow::Result<()> {
        missing()
    }
    pub fn close() -> anyhow::Result<()> {
        missing()
    }
    pub fn toast(_: &str) -> anyhow::Result<()> {
        missing()
    }
    pub fn haptic(_: i32) -> anyhow::Result<()> {
        missing()
    }
    pub fn copy_text(_: &str) -> anyhow::Result<()> {
        missing()
    }
}

pub use host::pick_theme;

/// Presents a sheet. What is done with it comes back as a
/// [`Workspace::sheet_answered`].
pub fn present_sheet(sheet: &Sheet) -> anyhow::Result<()> {
    host::present(&serde_json::to_string(sheet)?)
}

/// Redraws the sheet on screen in place: an error under its field, a row
/// removed.
pub fn update_sheet(sheet: &Sheet) -> anyhow::Result<()> {
    host::update(&serde_json::to_string(sheet)?)
}

/// Dismisses the sheet on screen, its work done.
pub fn close_sheet() -> anyhow::Result<()> {
    host::close()
}

/// Shows the toast, in place of any before it.
pub fn toast(toast: &Toast) -> anyhow::Result<()> {
    host::toast(&serde_json::to_string(toast)?)
}

/// Plays a haptic. Without a host to play it, nothing happens.
pub fn haptic(kind: Haptic) {
    let _ = host::haptic(kind.code());
}

/// Puts `text` on the system clipboard.
pub fn copy_text(text: &str) -> anyhow::Result<()> {
    host::copy_text(text)
}

/// How long GPUI waits before it calls a touch a long press.
const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether the latest touch was held long enough to be a long press. A
/// touch GPUI took for a tap, because its long-press timer fired late on a
/// busy main thread, still opens what a long press does.
pub fn held_as_long_press() -> bool {
    datalith_ui::fling::held().is_some_and(|held| held >= LONG_PRESS)
}
