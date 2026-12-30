use super::{BaseEdit, BaseIssue, number};
use crate::{MobileVault, VaultError, storage::validate};
use datalith_core::file_types::FileKind;
use datalith_vault::VaultCatalog;
use std::{path::Path, sync::Arc};

/// Validate a draft independently of folder access. Positions are one-based.
#[uniffi::export]
#[must_use]
pub fn validate_base(source: &str) -> Option<BaseIssue> {
    VaultCatalog::parse_base(source)
        .err()
        .map(|error| issue(source, format!("{error:#}")))
}

#[uniffi::export]
impl MobileVault {
    /// Keep the user's exact YAML, including comments and line endings.
    /// # Errors
    /// Rejects invalid definitions, read-only grants and non-Base paths.
    pub fn edit_base(
        self: Arc<Self>,
        path: String,
        expected: String,
        source: String,
    ) -> Result<Arc<BaseEdit>, VaultError> {
        validate(&path)?;
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        if FileKind::for_path(Path::new(&path)) != Some(FileKind::Base)
            || validate_base(&source).is_some()
        {
            return Err(VaultError::Unavailable);
        }
        Ok(Arc::new(BaseEdit {
            folder: None,
            vault: self,
            path,
            original: expected,
            source,
        }))
    }
}

/// Report malformed front matter in one-based note coordinates, including the opening fence.
#[uniffi::export]
#[must_use]
pub fn property_issue(source: &str) -> Option<BaseIssue> {
    let (header, _) = datalith_core::markdown::extract_frontmatter(source);
    let error = datalith_core::markdown::parse_frontmatter(&header?).error?;
    // The front matter parser trims leading whitespace before scanning the YAML.
    let skipped = source
        .strip_prefix("---")?
        .chars()
        .take_while(|c| c.is_whitespace())
        .filter(|&c| c == '\n')
        .count();
    let mut issue = yaml_issue(&error).unwrap_or(BaseIssue {
        line: 1,
        column: 1,
        message: error,
    });
    issue.line = issue.line.saturating_add(u32::try_from(skipped).ok()?);
    Some(issue)
}

fn yaml_issue(message: &str) -> Option<BaseIssue> {
    // The scanner detects a missing separator at the next token, after the unfinished key.
    let (problem, location) = message
        .rsplit_once(", while ")
        .filter(|(_, s)| s.starts_with("scanning ") || s.starts_with("parsing a flow "))
        .unwrap_or((message, message));
    let (_, start) = location.rsplit_once(" at line ")?;
    let (line, column) = start.split_once(" column ")?;
    let detail = problem.split_once(": ").map_or(problem, |(_, text)| text);
    Some(BaseIssue {
        line: line.parse().ok()?,
        column: column.parse().ok()?,
        message: detail
            .rsplit_once(" at line ")
            .map_or(detail, |(text, _)| text)
            .to_owned(),
    })
}

pub(super) fn issue(source: &str, message: String) -> BaseIssue {
    if let Some(issue) = yaml_issue(&message) {
        return issue;
    }
    let position = message
        .strip_prefix("line ")
        .and_then(|s| s.split_once(", column "))
        .and_then(|(l, r)| Some((l.parse().ok()?, r.split_once(':')?.0.parse().ok()?)));
    let (line, column) = position
        .or_else(|| semantic_position(source, &message))
        .unwrap_or((1, 1));
    BaseIssue {
        line,
        column,
        message,
    }
}

// Semantic errors come from the compiled model. Point to the named field in
// its view, falling back to the view name if the field is missing.
fn semantic_position(source: &str, message: &str) -> Option<(u32, u32)> {
    let name = message.split('"').nth(1);
    let field = message
        .split_once(" property \"")
        .and_then(|(_, s)| s.split('"').next())
        .or_else(|| {
            message
                .split_once("\".")
                .or_else(|| message.strip_prefix("view.").map(|s| ("", s)))
                .and_then(|(_, s)| s.split_whitespace().next())
        });
    let mut current = false;
    let mut fallback = None;
    let mut position = None;
    for (index, line) in source.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        let at = |token: &str| {
            let (prefix, _) = line.split_once(token)?;
            Some((
                number(index).saturating_add(1),
                number(prefix.chars().count()).saturating_add(1),
            ))
        };
        if message.starts_with("view ")
            && name.is_some()
            && trimmed
                .trim_start_matches('-')
                .trim_start()
                .starts_with("name:")
        {
            current = name.is_some_and(|n| {
                line.split_once(':').is_some_and(|(_, v)| {
                    v.split('#')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .trim_matches(['\'', '"'])
                        == n
                })
            });
            if current {
                fallback = at(name?);
            }
        }
        if let Some(token) = field {
            if let Some(hit) = at(token) {
                if current {
                    return Some(hit);
                }
                position.get_or_insert(hit);
            }
        } else if let Some(hit) = at(name.unwrap_or("views")) {
            position = Some(hit);
        }
    }
    fallback.or(position)
}

#[test]
fn property_issue_counts_from_the_opening_fence() {
    let note = "---\nstatus: Active\nlimzz\ntopic: Orange\n---\n\nSample";
    assert_eq!(
        property_issue(note).map(|issue| (issue.line, issue.column)),
        Some((3, 1))
    );
}

#[derive(uniffi::Record)]
pub struct BaseYamlHelp {
    pub prefix: u32,
    pub words: Vec<String>,
}

#[uniffi::export]
#[must_use]
pub fn base_yaml_help(source: &str, cursor: u32, properties: &[String]) -> BaseYamlHelp {
    let (prefix, words) = crate::editing::byte_at(source, cursor).map_or_else(
        || ("", Vec::new()),
        |offset| datalith_core::base::yaml::suggestions(source, offset, properties),
    );
    BaseYamlHelp {
        prefix: number(prefix.encode_utf16().count()),
        words,
    }
}

#[uniffi::export]
#[must_use]
pub fn base_yaml_view_line(source: &str, index: u32) -> u32 {
    number(datalith_core::base::yaml::view_line(
        source,
        usize::try_from(index).unwrap_or_default(),
    ))
}

#[uniffi::export]
#[must_use]
pub fn base_yaml_continuation(line: &str) -> Option<String> {
    datalith_core::base::yaml::continuation(line)
}

#[test]
fn yaml_completion_measures_the_replacement_in_utf16() {
    let source = "views:\n  - image: 🌱";
    let cursor = number(source.encode_utf16().count());
    let properties = ["🌱 notes".to_owned()];
    let help = base_yaml_help(source, cursor, &properties);
    assert_eq!(help.prefix, 2);
    assert_eq!(help.words, properties);
    assert_eq!(
        base_yaml_help(source, cursor.saturating_sub(1), &properties).words,
        Vec::<String>::new()
    );
}
