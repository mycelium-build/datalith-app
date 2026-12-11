//! Prompt views shared by every AI feature.
//!
//! Every prompt is a template under `templates/`, one folder per feature, rendered from these views.
//! A template's file extension picks its escaper:
//! `.xml` escapes every interpolation, so note content cannot forge the structure of a state,
//! while `.md` renders prose as written.

/// A note shown in a prompt: its path and its first meaningful lines.
#[derive(Clone, Debug)]
pub struct NoteView {
    /// The note's path as shown to the model.
    pub path: String,
    /// The note's first meaningful lines.
    pub lines: Vec<String>,
}

/// A folder shown in a prompt.
#[derive(Clone, Debug)]
pub struct FolderView {
    /// The folder's path as shown to the model.
    pub path: String,
    /// The purpose the user declared for the folder, when present.
    pub purpose: Option<String>,
    /// The direct child folder names, listed for the current folder only.
    pub children: Vec<String>,
    /// Samples of the notes already inside the folder.
    pub samples: Vec<NoteView>,
}
