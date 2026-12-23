//! Prompt views shared by every AI feature.
//!
//! Every prompt is a template under `templates/`, one folder per feature, rendered from these views.

/// A note shown in a prompt: its title, selected frontmatter metadata, and first meaningful lines.
#[derive(Clone, Debug)]
pub struct NoteView {
    /// The note's title (file stem), as shown to the model.
    pub title: String,
    /// Selected metadata pairs extracted from frontmatter (e.g. tags, aliases, category).
    pub metadata: Vec<(String, String)>,
    /// The note's first meaningful body lines.
    pub lines: Vec<String>,
}
