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

pub(super) fn issue(source: &str, message: String) -> BaseIssue {
    // The scanner detects a missing separator at the next token, after the unfinished key.
    if let Some((problem, context)) = message.rsplit_once(", while ")
        && (context.starts_with("scanning ") || context.starts_with("parsing a flow "))
        && let Some((_, start)) = context.rsplit_once(" at line ")
        && let Some((line, column)) = start.split_once(" column ")
        && let (Ok(line), Ok(column)) = (line.parse(), column.parse())
    {
        let detail = problem.split_once(": ").map_or(problem, |(_, text)| text);
        return BaseIssue {
            line,
            column,
            message: detail
                .rsplit_once(" at line ")
                .map_or(detail, |(text, _)| text)
                .to_owned(),
        };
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
