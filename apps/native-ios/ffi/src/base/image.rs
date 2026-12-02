//! Ported from `crates/datalith-ui/src/viewers/base/cards/image.rs`.
use super::snapshot::BaseRow;

/// A card image target after normalization:
/// either a remote URL or a vault-relative local reference awaiting resolution.
// Source: crates/datalith-ui/src/viewers/base/cards/image.rs
pub(super) enum CardImageTarget {
    External(String),
    Local(String),
}

// Source: crates/datalith-ui/src/viewers/base/cards/image.rs
pub(super) fn card_image_target(
    source: &str,
    row: &BaseRow,
    projection_index: &std::collections::HashMap<String, usize>,
) -> Option<CardImageTarget> {
    let position = projection_index.get(source)?;
    let value = row.values.get(*position)?.as_str()?;
    let target = normalize_card_image_target(value);
    if target.is_empty() {
        return None;
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        return Some(CardImageTarget::External(target));
    }
    Some(CardImageTarget::Local(
        percent_encoding::percent_decode_str(&target)
            .decode_utf8_lossy()
            .to_string(),
    ))
}

/// Every distinct local target across the snapshot needing catalog lookup.
// Source: crates/datalith-ui/src/viewers/base/cards/image.rs
pub(super) fn collect_card_image_targets(
    source: &str,
    rows: &[BaseRow],
    projection_index: &std::collections::HashMap<String, usize>,
) -> std::collections::BTreeSet<String> {
    rows.iter()
        .filter_map(
            |row| match card_image_target(source, row, projection_index)? {
                CardImageTarget::External(_) => None,
                CardImageTarget::Local(target) => Some(target),
            },
        )
        .collect()
}

// Source: crates/datalith-ui/src/viewers/base/cards/image.rs
pub(super) fn resolve_card_image(
    source: &str,
    row: &BaseRow,
    projection_index: &std::collections::HashMap<String, usize>,
    root: &std::path::Path,
    resolved: &std::collections::BTreeMap<String, Option<std::path::PathBuf>>,
) -> Option<String> {
    match card_image_target(source, row, projection_index)? {
        CardImageTarget::External(url) => Some(url),
        CardImageTarget::Local(target) => {
            let relative_candidate = row.path.parent().map_or_else(
                || root.join(&target),
                |parent| root.join(parent).join(&target),
            );
            if datalith_vault::source::is_file(&relative_candidate) {
                return crate::relative(
                    root,
                    &datalith_vault::path::normalized_path(&relative_candidate),
                );
            }
            resolved
                .get(&target)?
                .clone()
                .filter(|path| datalith_vault::source::is_file(path))
                .and_then(|path| crate::relative(root, &path))
        }
    }
}

// Source: crates/datalith-ui/src/viewers/base/cards/image.rs
pub(super) fn normalize_card_image_target(value: &str) -> String {
    let value = value.trim();
    let value = value
        .strip_prefix("![[")
        .and_then(|value| value.strip_suffix("]]"))
        .or_else(|| {
            value
                .strip_prefix("[[")
                .and_then(|value| value.strip_suffix("]]"))
        })
        .unwrap_or(value);
    let value = value
        .split_once("](")
        .map_or(value, |(_, value)| value.strip_suffix(')').unwrap_or(value));
    value
        .split_once('|')
        .map_or(value, |(target, _)| target)
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_string()
}
