use super::{EditorChange, byte_at};
use datalith_core::markdown::editing;
pub use datalith_core::markdown::editing::NoteAction;

#[uniffi::remote(Enum)]
pub enum NoteAction {
    Plain,
    H1,
    H2,
    H3,
    H4,
    H5,
    CycleHeading,
    Task,
    Bullet,
    Number,
    Quote,
    Bold,
    Italic,
    WikiLink,
    Strike,
    InlineCode,
    CodeBlock,
    MoveUp,
    MoveDown,
}

/// One source replacement, with both returned offsets inside the edited text.
#[uniffi::export]
#[must_use]
pub fn apply_note_action(
    source: String,
    start: u32,
    end: u32,
    action: NoteAction,
) -> Option<EditorChange> {
    let start = byte_at(&source, start)?;
    let end = byte_at(&source, end)?;
    EditorChange::from_bytes(editing::apply_note_action(source, start, end, action)?)
}

/// Additional formatting states. Bold, italic and links are supplied by `active_styles`.
#[uniffi::export]
#[must_use]
pub fn active_note_actions(source: &str, start: u32, end: u32) -> Vec<NoteAction> {
    let (Some(a), Some(b)) = (byte_at(source, start), byte_at(source, end)) else {
        return Vec::new();
    };
    editing::active_note_actions(source, a, b)
}
