/// What a person can do in the app.
///
/// Each app performs every case through an exhaustive `switch`, so an app that misses one does
/// not build, and `tests/apps.rs` requires a UI test of each case on both platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Function {
    /// Opens the embedded documentation vault on its welcome note.
    OpenDocumentation,
}
