pub(super) const TODO_ROW_HEIGHT: f32 = if cfg!(any(target_os = "android", target_os = "ios")) {
    52.
} else {
    32.
};
/// The second line of a task on a touch screen that has a priority, a
/// project or a context: its tags, each a filter.
pub(super) const TODO_TAGS_HEIGHT: f32 = 22.;
pub(super) const TODO_NEW_ROW_HEIGHT: f32 = if cfg!(any(target_os = "android", target_os = "ios")) {
    48.
} else {
    36.
};

pub(super) const TODO_HEADER_HEIGHT: f32 = 40.0;

pub(super) const TODO_PILL_PADDING_H: f32 = 6.0;
pub(super) const TODO_PILL_RADIUS: f32 = 4.0;

pub(super) const TODO_INDENT_PX: f32 = 20.0;

pub(super) const TODO_COL_EXPAND: f32 = 24.0;
pub(super) const TODO_COL_CHECK: f32 = 24.0;
pub(super) const TODO_COL_PRIORITY: f32 = 56.0;
pub(super) const TODO_COL_DATE: f32 = 90.0;
