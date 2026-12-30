//! Rules for creating one child or deriving a portable file name from shared content.

#[derive(Clone, Copy)]
pub enum ChildKind {
    Note,
    Tasks,
    Base,
    Folder,
}

const fn refused_name_character(c: char) -> bool {
    c.is_control() || matches!(c, '/' | '\\' | '"' | '*' | ':' | '<' | '>' | '?' | '|')
}

/// Existing provider names need only the character check, without trimming.
#[must_use]
pub fn has_refused_name_character(name: &str) -> bool {
    name.contains(refused_name_character)
}

/// Explain the first refusal before preparing a typed name for creation or rename.
/// Outer spaces are dropped, never refused: keyboards add one after each suggested word.
#[must_use]
pub fn invalid_name_text(name: &str) -> Option<String> {
    if let Some(bad) = name.chars().find(|&c| refused_name_character(c)) {
        return Some(if bad.is_control() {
            "A name cannot contain a control character.".to_owned()
        } else {
            format!("A name cannot contain “{bad}”.")
        });
    }
    let typed = name.trim();
    Some(
        if typed.is_empty() {
            "Enter a name."
        } else if typed.starts_with('.') {
            "A name cannot start with a dot."
        } else if typed.ends_with('.') {
            "A name cannot end with a dot."
        } else {
            return None;
        }
        .to_owned(),
    )
}

/// A single safe child name, with the appropriate extension for the creation menu.
#[must_use]
pub fn child_name(kind: ChildKind, input: &str) -> Option<String> {
    if invalid_name_text(input).is_some() {
        return None;
    }
    let name = input.trim();
    let ext = match kind {
        ChildKind::Note => ".md",
        ChildKind::Tasks => ".todotxt",
        ChildKind::Base => ".base",
        ChildKind::Folder => "",
    };
    Some(if name.to_lowercase().ends_with(ext) {
        name.to_owned()
    } else {
        format!("{name}{ext}")
    })
}

/// Derive a note title from the first line or URL host, if usable.
#[must_use]
pub fn shared_note_title(title: &str, content: &str) -> Option<String> {
    let source = [title, content]
        .into_iter()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let source = source
        .strip_prefix("https://")
        .or_else(|| source.strip_prefix("http://"))
        .and_then(|url| url.split(['/', '?', '#']).next())
        .and_then(|authority| authority.rsplit('@').next())
        .map_or(source, |host| host.strip_prefix("www.").unwrap_or(host));
    let mut name = String::new();
    for c in source.lines().next().unwrap_or_default().chars() {
        if name.len().saturating_add(c.len_utf8()) > 200 {
            break;
        }
        if refused_name_character(c) {
            name.push(' ');
        } else {
            name.push(c);
        }
    }
    let cleaned = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

/// Keep the extension when shortening an attachment name to 240 bytes.
#[must_use]
pub fn safe_shared_filename(filename: &str) -> Option<String> {
    let clean = filename.replace(refused_name_character, "-");
    let name = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return None;
    }
    if name.len() <= 240 {
        return Some(name.to_owned());
    }
    let extension = name
        .rfind('.')
        .and_then(|i| name.get(i..))
        .filter(|ext| ext.len() < 236)
        .unwrap_or_default();
    let end = name.floor_char_boundary(240_usize.saturating_sub(extension.len()));
    let stem = name
        .split_at(end)
        .0
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    Some(format!("{stem}{extension}"))
}

#[cfg(test)]
mod tests {
    use super::{ChildKind, child_name};

    #[test]
    fn creation_stays_inside_the_folder() {
        assert_eq!(
            child_name(ChildKind::Note, "Note").as_deref(),
            Some("Note.md")
        );
        for name in ["..", "../escape", "a/b", " ", "a\\b"] {
            assert!(child_name(ChildKind::Folder, name).is_none());
        }
    }

    #[test]
    fn typed_names_drop_outer_spaces_before_adding_extensions() {
        for kind in [
            ChildKind::Note,
            ChildKind::Folder,
            ChildKind::Tasks,
            ChildKind::Base,
        ] {
            assert_eq!(child_name(kind, "Report "), child_name(kind, "Report"));
            assert!(child_name(kind, "Report ").is_some_and(|name| !name.contains(' ')));
        }
    }

    #[test]
    fn typed_names_and_existing_leaf_names_have_distinct_rules() {
        use super::{has_refused_name_character, invalid_name_text};
        for name in ["Café", "  Note", "Report ", "July 12.05", "📁"] {
            assert_eq!(invalid_name_text(name), None);
            assert!(child_name(ChildKind::Note, name).is_some());
            assert!(!has_refused_name_character(name));
        }
        for (name, reason) in [
            ("", "Enter a name."),
            ("   ", "Enter a name."),
            ("  .hidden", "A name cannot start with a dot."),
            ("Report.", "A name cannot end with a dot."),
            ("Report. ", "A name cannot end with a dot."),
        ] {
            assert_eq!(invalid_name_text(name).as_deref(), Some(reason));
            assert_eq!(child_name(ChildKind::Note, name), None);
            assert!(!has_refused_name_character(name));
        }
        for bad in "/\\\"*:<>?|".chars() {
            let name = format!("a{bad}b");
            assert_eq!(
                invalid_name_text(&name),
                Some(format!("A name cannot contain “{bad}”."))
            );
            assert!(has_refused_name_character(&name));
            assert_eq!(child_name(ChildKind::Folder, &name), None);
        }
        for invalid in ["\tA", "A\n", "A\u{85}", "\u{7f}"] {
            assert_eq!(
                invalid_name_text(invalid).as_deref(),
                Some("A name cannot contain a control character.")
            );
            assert!(has_refused_name_character(invalid));
            assert_eq!(child_name(ChildKind::Folder, invalid), None);
        }
    }
}
