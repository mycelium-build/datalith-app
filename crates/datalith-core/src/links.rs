use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct LinkOccurrence {
    pub target: String,
    /// True when the occurrence was authored as an embed (`![[target]]`).
    pub is_embed: bool,
    pub range: Range<usize>,
}

/// In a table the final backslash escapes the alias separator, not the path.
pub(crate) fn before_alias(authored: &str) -> &str {
    authored.split_once('|').map_or(authored, |(target, _)| {
        target.strip_suffix('\\').unwrap_or(target)
    })
}

fn raw_target(authored: &str) -> &str {
    let target = before_alias(authored);
    target.split_once('#').map_or(target, |(path, _)| path)
}

#[must_use]
pub fn normalized_target(authored: &str) -> String {
    raw_target(authored)
        .trim()
        .trim_start_matches('/')
        .replace('\\', "/")
}

/// Converts a vault-relative path into the qualified wiki-link target.
///
/// Markdown keeps the existing wiki-link convention of omitting `.md`.
/// Other files keep their full path and extension.
#[must_use]
pub fn qualified_target(path: &str) -> String {
    let suffix_start = path.len().saturating_sub(3);
    if path
        .get(suffix_start..)
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".md"))
    {
        path.get(..suffix_start).unwrap_or_default().to_string()
    } else {
        path.to_string()
    }
}

// Byte-cursor arithmetic below is bounded by the length of each line and cannot overflow.
#[allow(clippy::arithmetic_side_effects)]
#[must_use]
pub fn occurrences(source: &str) -> Vec<LinkOccurrence> {
    let mut result = Vec::new();
    let mut fenced = false;
    let mut line_start = 0;
    for line_with_ending in source.split_inclusive('\n') {
        let line = line_with_ending
            .strip_suffix('\n')
            .unwrap_or(line_with_ending);
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            line_start += line_with_ending.len();
            continue;
        }
        if fenced {
            line_start += line_with_ending.len();
            continue;
        }
        let bytes = line.as_bytes();
        let mut cursor = 0;
        let mut inline = false;
        while cursor < bytes.len() {
            if bytes.get(cursor) == Some(&b'`') {
                inline = !inline;
                cursor += 1;
                continue;
            }
            if !inline {
                if bytes
                    .get(cursor..)
                    .is_some_and(|suffix| suffix.starts_with(b"![["))
                    && let Some(length) =
                        line.get(cursor + 3..).and_then(|suffix| suffix.find("]]"))
                {
                    let content_start = cursor + 3;
                    let content_end = content_start + length;
                    let authored = line.get(content_start..content_end).unwrap_or("");
                    push_occurrence(&mut result, authored, true, line_start + content_start);
                    cursor = content_end + 2;
                    continue;
                }
                if bytes
                    .get(cursor..)
                    .is_some_and(|suffix| suffix.starts_with(b"[["))
                    && let Some(length) =
                        line.get(cursor + 2..).and_then(|suffix| suffix.find("]]"))
                {
                    let content_start = cursor + 2;
                    let content_end = content_start + length;
                    let authored = line.get(content_start..content_end).unwrap_or("");
                    push_occurrence(&mut result, authored, false, line_start + content_start);
                    cursor = content_end + 2;
                    continue;
                }
            }
            cursor += 1;
        }
        line_start += line_with_ending.len();
    }
    result
}

fn push_occurrence(
    result: &mut Vec<LinkOccurrence>,
    authored: &str,
    is_embed: bool,
    offset: usize,
) {
    let raw = raw_target(authored);
    let target = normalized_target(raw);
    if !target.is_empty() {
        let leading = raw.len().saturating_sub(raw.trim_start().len());
        let trailing = raw.trim_end().len();
        result.push(LinkOccurrence {
            target,
            is_embed,
            range: offset.saturating_add(leading)..offset.saturating_add(trailing),
        });
    }
}

/// The authored link text that points at `path` after a rename.
///
/// Keeps the shape the author used:
/// a bare name stays a bare name, a qualified target stays qualified, and an explicit extension is preserved.
#[must_use]
pub fn replacement_target(authored: &str, path: &Path, root: &Path) -> String {
    let qualified = authored.contains(['/', '\\']);
    let include_extension = Path::new(authored).extension().is_some();
    let relative = path.strip_prefix(root).unwrap_or(path);
    let selected = if qualified {
        relative.to_path_buf()
    } else {
        PathBuf::from(relative.file_name().unwrap_or(relative.as_os_str()))
    };
    let selected = if include_extension {
        selected
    } else {
        selected.with_extension("")
    };
    selected.to_string_lossy().replace('\\', "/")
}

#[must_use]
pub fn rewrite(source: &str, replacements: &[(usize, String)]) -> String {
    let occurrences = occurrences(source);
    let mut edits = replacements
        .iter()
        .filter_map(|(ordinal, replacement)| {
            occurrences
                .get(*ordinal)
                .map(|link| (link.range.clone(), replacement))
        })
        .collect::<Vec<_>>();
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut result = source.to_owned();
    for (range, replacement) in edits {
        result.replace_range(range, replacement);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_links_and_embeds_outside_code() {
        let source = "[[A]] ![[folder/B|image]] `[[inline]]`\n```md\n[[fenced]]\n```";
        let found = occurrences(source);
        assert_eq!(
            found
                .iter()
                .map(|link| link.target.as_str())
                .collect::<Vec<_>>(),
            ["A", "folder/B"]
        );
        assert_eq!(&source[found[1].range.clone()], "folder/B");
    }

    #[test]
    fn only_a_backslash_before_an_alias_pipe_is_outside_the_target() {
        let source = r"| [[Paris\|Ma ville]] [[Paris#Nord\|N]] [[Paris#^id\|B]] ![[France\Paris\|300]] |
[[Paris\]] [Paris](Paris.md)";
        let found = occurrences(source);
        assert_eq!(
            found
                .iter()
                .map(|link| link.target.as_str())
                .collect::<Vec<_>>(),
            ["Paris", "Paris", "Paris", "France/Paris", "Paris/"]
        );
        assert_eq!(&source[found[4].range.clone()], "Paris\\");
        assert_eq!(normalized_target(r"France\Paris\|Ma ville"), "France/Paris");
        let edits = [
            (0, "Lutèce".into()),
            (1, "Lutèce".into()),
            (2, "Lutèce".into()),
            (3, "France/Lutèce".into()),
        ];
        assert_eq!(
            rewrite(source, &edits),
            r"| [[Lutèce\|Ma ville]] [[Lutèce#Nord\|N]] [[Lutèce#^id\|B]] ![[France/Lutèce\|300]] |
[[Paris\]] [Paris](Paris.md)"
        );
    }

    #[test]
    fn rename_replacements_keep_the_authored_shape() {
        let root = Path::new("/vault");
        let renamed = Path::new("/vault/New/Note.md");
        assert_eq!(replacement_target("Note", renamed, root), "Note");
        assert_eq!(replacement_target("Note.md", renamed, root), "Note.md");
        assert_eq!(replacement_target("Old/Note", renamed, root), "New/Note");
        assert_eq!(
            replacement_target("Old/Note.md", renamed, root),
            "New/Note.md"
        );
        assert_eq!(
            replacement_target("Old\\Note.md", renamed, root),
            "New/Note.md"
        );
    }
}
