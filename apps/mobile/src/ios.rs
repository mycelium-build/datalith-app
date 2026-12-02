use super::workspace::{Command, ScreenControls, Workspace};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Entity, Modifiers, PinchEvent, PlatformInput, TouchPhase, Window, point, px};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_void},
};

unsafe extern "C" {
    fn UIAccessibilityIsReduceMotionEnabled() -> bool;
    fn datalith_install_controls(view: *mut c_void, background: u32, icons: *const c_char);
    fn datalith_set_controls_json(json: *const c_char, background: u32);
    fn datalith_preferred_text_size() -> f64;
    fn datalith_system_dark() -> bool;
    fn datalith_hinge_status() -> i32;
    fn datalith_starting_pinch() -> bool;
    fn datalith_fold_center(x: *mut f32, y: *mut f32);
}

/// `UIKit` is asking the Metal view whether our two-finger recognizer may begin.
pub fn starting_pinch() -> bool {
    // Both the recognizer and GPUI dispatch on the main thread.
    unsafe { datalith_starting_pinch() }
}

/// Host events that are not user commands.
pub const LAYOUT: &str = "layout";
pub const FOLDER_PICKED: &str = "folder-picked";
pub const TEXT_SIZE: &str = "text-size";
pub const APPEARANCE: &str = "appearance";
/// Reduce Motion turned on or off.
pub const REDUCE_MOTION: &str = "reduce-motion";
/// A step of a two-finger pinch: `pinch:<phase>:<factor>:<x>:<y>`, where the
/// phase is `began`, `changed` or `ended`, the factor is the change in scale
/// since the previous step and the point is between the fingers.
const PINCH: &str = "pinch:";

type Dispatch = Box<dyn FnMut(&str)>;
thread_local! {
    static ACTION: RefCell<Option<Dispatch>> = RefCell::default();
    static APPLIED: RefCell<String> = RefCell::default();
}

pub fn attach(view: &Entity<Workspace>, window: &Window, cx: &App) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::UiKit(native) = handle.as_raw() else {
        return;
    };
    let handle = window.window_handle();
    let view = view.downgrade();
    let mut app = cx.to_async();
    ACTION.with_borrow_mut(|slot| {
        *slot = Some(Box::new(move |id| {
            let _ = handle.update(&mut app, |_, window, cx| {
                if id == REDUCE_MOTION {
                    cx.set_reduce_motion(reduce_motion());
                    return;
                }
                // GPUI delivers it as a trackpad's pinch, to what is under the
                // fingers, like any other pointer event.
                if let Some(pinch) = id.strip_prefix(PINCH).and_then(pinch_event) {
                    window.dispatch_event(PlatformInput::Pinch(pinch), cx);
                    return;
                }
                let _ = view.update(cx, |v, cx| match id {
                    LAYOUT => cx.notify(),
                    FOLDER_PICKED => v.receive_folder(window, cx),
                    TEXT_SIZE => Workspace::system_text_size_changed(cx),
                    APPEARANCE => v.system_appearance_changed(window, cx),
                    id => {
                        if let Some(command) = Command::from_id(id) {
                            v.run(command, None, window, cx);
                        }
                    }
                });
            });
        }));
    });
    let background: u32 = gpui_kit::Rgba::from(cx.theme().background).into();
    let icons: std::collections::BTreeMap<_, _> = ScreenControls::FILE_COMMANDS
        .into_iter()
        .filter_map(|cmd| {
            Some((
                cmd.id(),
                crate::workspace::sheet::pixel_icon(cmd.pixel_icon()?)?,
            ))
        })
        .collect();
    let icons = CString::new(serde_json::to_string(&icons).unwrap_or_default()).unwrap_or_default();
    // UIKit retains the window's content controller on the main thread.
    unsafe {
        datalith_install_controls(native.ui_view.as_ptr(), background, icons.as_ptr());
    }
}

/// Reads a step of the pinch that `UIKit` sends.
fn pinch_event(step: &str) -> Option<PinchEvent> {
    let mut parts = step.split(':');
    let phase = match parts.next()? {
        "began" => TouchPhase::Started,
        "changed" => TouchPhase::Moved,
        "ended" => TouchPhase::Ended,
        "cancelled" => TouchPhase::Cancelled,
        _ => return None,
    };
    let mut number = || parts.next()?.parse::<f32>().ok().filter(|n| n.is_finite());
    let (factor, x, y) = (number()?, number()?, number()?);
    Some(PinchEvent {
        position: point(px(x), px(y)),
        delta: factor - 1.,
        modifiers: Modifiers::default(),
        phase,
    })
}

pub fn dispatch(id: &str) {
    ACTION.with_borrow_mut(|slot| {
        if let Some(dispatch) = slot {
            dispatch(id);
        }
    });
}

/// Called by `Controls.m` with a command id or a host event.
#[unsafe(no_mangle)]
pub extern "C" fn datalith_mobile_command(id: *const c_char) {
    if id.is_null() {
        return;
    }
    let id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    dispatch(&id);
}

/// Called by `Controls.m` with each sample of a touch, before GPUI sees it:
/// the touch, its phase (began, moved, ended, cancelled), where it is in
/// points and when the screen took it, in seconds of the system uptime.
#[unsafe(no_mangle)]
pub extern "C" fn datalith_touch(finger: u64, phase: i32, x: f32, y: f32, seconds: f64) {
    let phase = match phase {
        0 => TouchPhase::Started,
        1 => TouchPhase::Moved,
        2 => TouchPhase::Ended,
        _ => TouchPhase::Cancelled,
    };
    datalith_ui::fling::touch(finger, phase, point(x, y), seconds);
}

/// Sends the bar model to `UIKit` when it changes. Called during main-thread
/// layout; `UIKit` schedules and coalesces the update.
pub fn update(controls: &ScreenControls, background: gpui_kit::Hsla) {
    let Ok(json) = serde_json::to_string(controls) else {
        return;
    };
    let background: u32 = gpui_kit::Rgba::from(background).into();
    let key = format!("{background}:{json}");
    if APPLIED.with_borrow(|applied| *applied == key) {
        return;
    }
    let Ok(json) = CString::new(json) else {
        return;
    };
    APPLIED.with_borrow_mut(|applied| *applied = key);
    unsafe {
        datalith_set_controls_json(json.as_ptr(), background);
    }
}

/// The Dynamic Type body size, in points, when `UIKit` reports a usable one.
pub fn preferred_text_size() -> Option<f32> {
    let size = unsafe { datalith_preferred_text_size() };
    // Dynamic Type sizes are whole points from 14 to 53.
    format!("{size:.0}").parse().ok().filter(|s: &f32| *s > 0.)
}

/// Whether the device is a foldable held half open. `UIKit` reports the
/// hinge of the window's display as closed, partially open or fully open
/// (`UIHinge.status`, iOS 27.1); it reports no hinge on other devices.
pub fn half_open() -> bool {
    /// `UIHingeStatusPartiallyOpen`.
    const PARTIALLY_OPEN: i32 = 2;
    unsafe { datalith_hinge_status() == PARTIALLY_OPEN }
}

/// Where the fold of the display crosses the window's view, in its points.
pub fn fold_center() -> (f32, f32) {
    let (mut x, mut y) = (0., 0.);
    unsafe { datalith_fold_center(&raw mut x, &raw mut y) };
    (x, y)
}

/// Whether the system appearance is dark. The window's own appearance
/// follows the app's theme, so it cannot tell.
pub fn system_dark() -> bool {
    unsafe { datalith_system_dark() }
}

/// `UIKit` exposes the active device preference on its main thread.
pub fn reduce_motion() -> bool {
    unsafe { UIAccessibilityIsReduceMotionEnabled() }
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "The Android cache lookup can fail"
)]
pub fn share_cache() -> anyhow::Result<std::path::PathBuf> {
    Ok(std::env::temp_dir())
}

pub fn share_file(file: &std::path::Path, image: bool) -> anyhow::Result<()> {
    unsafe extern "C" {
        fn datalith_share_file(path: *const c_char, image: bool) -> bool;
    }
    let path = CString::new(file.as_os_str().as_encoded_bytes())?;
    anyhow::ensure!(
        unsafe { datalith_share_file(path.as_ptr(), image) },
        "Share sheet unavailable"
    );
    Ok(())
}

/// `UIKit` buttons sit exactly in the slots GPUI laid out, including the
/// translation of a drawer while the finger is on it. Slots not painted in
/// this frame disappear (page, keyboard, hidden dock or closed drawer).
#[derive(Clone, Copy)]
pub enum Bar {
    Sidebar,
    Content,
}

#[derive(Clone, Copy, Default, PartialEq)]
#[repr(C)]
struct BarFrame {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, Default)]
struct Frames {
    sidebar: BarFrame,
    content: BarFrame,
}

thread_local! {
    static PAINTED_BARS: std::cell::Cell<Frames> = std::cell::Cell::default();
}

pub fn toolbar_slot(bar: Bar) -> impl gpui_kit::IntoElement {
    use gpui_kit::Styled as _;
    gpui_kit::canvas(
        |_, _, _| {},
        move |bounds, (), _, _| {
            let frame = BarFrame {
                x: bounds.origin.x.into(),
                y: bounds.origin.y.into(),
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
            };
            PAINTED_BARS.with(|cell| {
                let mut frames = cell.get();
                match bar {
                    Bar::Sidebar => frames.sidebar = frame,
                    Bar::Content => frames.content = frame,
                }
                cell.set(frames);
            });
        },
    )
    .w_full()
    .h(px(match bar {
        Bar::Sidebar => 44.,
        Bar::Content => 56.,
    }))
    .flex_none()
}

pub fn place_toolbars(show_content: bool) -> impl gpui_kit::IntoElement {
    use gpui_kit::Styled as _;
    unsafe extern "C" {
        fn datalith_place_toolbars(sidebar: BarFrame, content: BarFrame);
    }
    gpui_kit::canvas(
        |_, _, _| {},
        move |_, (), _, _| {
            let frames = PAINTED_BARS.take();
            // Items arrive asynchronously in UIKit. Visibility and geometry must
            // come from the same paint, especially as the editor gives up its bar.
            let content = if show_content {
                frames.content
            } else {
                BarFrame::default()
            };
            unsafe {
                datalith_place_toolbars(frames.sidebar, content);
            }
        },
    )
    .absolute()
    .size_full()
}
