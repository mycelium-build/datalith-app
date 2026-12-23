use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::Value as Json;

use crate::source;

const FRONTMATTER_SCAN_CAP_BYTES: usize = 1024 * 1024;

/// Sets one frontmatter key to `value`, or removes it when `value` is `None`.
///
/// A note without frontmatter gains a fresh block on set,
/// deleting the last key removes the block entirely.
/// The file is replaced atomically via temp file + rename.
///
/// # Errors
/// Returns an error for a read-only note, invalid frontmatter, or failure to rewrite the file.
pub fn update_frontmatter(path: &Path, key: &str, value: Option<&serde_json::Value>) -> Result<()> {
    source::ensure_writable(path)?;

    let mut file =
        fs::File::open(path).with_context(|| format!("Failed to read {}", path.display()))?;
    // Read only the scan prefix (at most 1 MiB) to locate the closing `\n---`.
    let mut prefix = Vec::with_capacity(FRONTMATTER_SCAN_CAP_BYTES);
    let scanned = std::io::Read::take(
        &mut file,
        u64::try_from(FRONTMATTER_SCAN_CAP_BYTES).unwrap_or(u64::MAX),
    )
    .read_to_end(&mut prefix)
    .with_context(|| format!("Failed to read {}", path.display()))?;
    prefix.truncate(scanned);

    let (frontmatter_range, body_offset) = locate_frontmatter(&prefix);

    let mut mapping: Vec<(yaml_serde::Value, yaml_serde::Value)> =
        if let Some(range) = frontmatter_range {
            let content = String::from_utf8_lossy(prefix.get(range.0..range.1).unwrap_or(&[]))
                .trim()
                .to_string();
            match yaml_serde::from_str::<yaml_serde::Value>(&content) {
                Ok(yaml_serde::Value::Mapping(entries)) => entries.into_iter().collect(),
                _ => bail!("Invalid YAML frontmatter in {}", path.display()),
            }
        } else {
            Vec::new()
        };

    mapping.retain(|(k, _)| k.as_str() != Some(key));
    if let Some(value) = value {
        mapping.push((
            yaml_serde::Value::String(key.to_string()),
            yaml_serde::to_value(value)?,
        ));
    }

    let new_prefix: Vec<u8> = if mapping.is_empty() {
        Vec::new()
    } else {
        let mut new_mapping = yaml_serde::Mapping::new();
        for (k, v) in mapping {
            new_mapping.insert(k, v);
        }
        let dumped = yaml_serde::to_string(&yaml_serde::Value::Mapping(new_mapping))
            .with_context(|| format!("Failed to serialize frontmatter for {}", path.display()))?;
        let mut block = String::from("---\n");
        block.push_str(dumped.trim());
        block.push_str("\n---\n");
        block.into_bytes()
    };

    // Write to a temp sibling, then atomically replace.
    let temp_name = format!(
        ".{}.datalith-tmp-{:016x}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("note"),
        rand::random::<u64>()
    );
    let temp_path = path.with_file_name(temp_name);
    {
        let mut tmp = fs::File::create(&temp_path)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        tmp.write_all(&new_prefix)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        file.seek(SeekFrom::Start(
            u64::try_from(body_offset).unwrap_or(u64::MAX),
        ))?;
        if frontmatter_range.is_some() {
            let mut head = [0u8; 2];
            let read = file
                .read(&mut head)
                .with_context(|| format!("Failed to read {}", path.display()))?;
            if read == 2 && head.as_slice() == b"\r\n" {
                // consumed the CRLF
            } else if read >= 1 && head.first() == Some(&b'\n') {
                file.seek(SeekFrom::Current(-1))?;
            } else if read > 0 {
                file.seek(SeekFrom::Start(
                    u64::try_from(body_offset).unwrap_or(u64::MAX),
                ))?;
            }
        }
        std::io::copy(&mut file, &mut tmp)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        tmp.sync_all()
            .with_context(|| format!("Failed to write {}", path.display()))?;
    }
    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error).with_context(|| format!("Failed to write {}", path.display()));
    }
    Ok(())
}

/// Returns `((frontmatter_content_start, closing_newline_index), body_offset)`
/// matching `extract_frontmatter`: leading `---`, closing `\n---`.
fn locate_frontmatter(prefix: &[u8]) -> (Option<(usize, usize)>, usize) {
    if !prefix.starts_with(b"---") {
        return (None, 0);
    }
    if prefix.len() < 4 {
        return (None, 0);
    }
    // Search for b"\n---" starting after the opening delimiter.
    let needle = b"\n---";
    for (i, window) in prefix.windows(4).enumerate() {
        if i < 3 {
            continue;
        }
        if window == needle {
            let body_offset = i.saturating_add(4);
            return (Some((3, i)), body_offset);
        }
    }
    (None, 0)
}

/// Splice one scalar into an original note, leaving unrelated bytes intact.
/// Reparse both mappings so unsupported YAML, aliases and stale cells fail closed.
/// # Errors
/// Returns an error when the indexed value changed or a safe splice cannot be proved.
pub fn patch_property(
    source: &str,
    key: &str,
    expected: Option<&Json>,
    value: Option<&Json>,
) -> Result<String> {
    let (bom, source) = source
        .strip_prefix('\u{feff}')
        .map_or(("", source), |s| ("\u{feff}", s));
    let newline = if source
        .split_once('\n')
        .is_some_and(|(first, _)| first.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    };
    let (opening, yaml, closing, body) = split_header(source)?;
    let mut desired = mapping(yaml)?;
    anyhow::ensure!(desired.get(key) == expected, "The property has changed");
    if expected == value {
        return Ok(format!("{bom}{source}"));
    }
    anyhow::ensure!(
        !matches!(expected, Some(Json::Array(_) | Json::Object(_))),
        "Structured property"
    );
    let replacement = value.map(serde_json::to_string).transpose()?;
    let patched = if expected.is_some() {
        splice_scalar(yaml, key, replacement.as_deref())?
    } else {
        let name = serde_json::to_string(key)?;
        format!(
            "{yaml}{name}: {}{newline}",
            replacement.as_deref().unwrap_or_default()
        )
    };
    if let Some(new) = value {
        desired.insert(key.to_owned(), new.clone());
    } else {
        desired.remove(key);
    }
    anyhow::ensure!(mapping(&patched)? == desired, "Unsafe YAML edit");
    if desired.is_empty() && patched.is_empty() {
        return Ok(format!("{bom}{body}"));
    }
    if opening.is_empty() {
        return Ok(format!("{bom}---{newline}{patched}---{newline}{body}"));
    }
    Ok(format!("{bom}{opening}{patched}{closing}{body}"))
}

fn split_header(source: &str) -> Result<(&str, &str, &str, &str)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim() != "---" {
        anyhow::ensure!(
            !first.trim_start().starts_with("---"),
            "Ambiguous frontmatter"
        );
        return Ok(("", "", "", source));
    }
    anyhow::ensure!(matches!(first, "---\n" | "---\r\n"), "Invalid frontmatter");
    let mut end = first.len();
    for line in lines {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return Ok((
                first,
                source.get(first.len()..end).context("header")?,
                line,
                source
                    .get(end.saturating_add(line.len())..)
                    .context("body")?,
            ));
        }
        anyhow::ensure!(!line.starts_with("---"), "Ambiguous delimiter");
        end = end.saturating_add(line.len());
    }
    bail!("Unclosed frontmatter")
}

fn mapping(yaml: &str) -> Result<serde_json::Map<String, Json>> {
    if yaml
        .lines()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        return Ok(serde_json::Map::new());
    }
    let parsed = yaml_serde::from_str::<yaml_serde::Mapping>(yaml)?;
    Ok(serde_json::from_value(serde_json::to_value(parsed)?)?)
}

fn splice_scalar(yaml: &str, key: &str, new: Option<&str>) -> Result<String> {
    let mut output = String::new();
    let mut found = false;
    for line in yaml.split_inclusive('\n') {
        let Some((name, rest)) = line.split_once(':').filter(|(name, _)| {
            !name.starts_with([' ', '\t', '#'])
                && yaml_serde::from_str::<String>(name).is_ok_and(|k| k == key)
        }) else {
            output.push_str(line);
            continue;
        };
        anyhow::ensure!(!found, "Duplicate property");
        found = true;
        let scalar = rest.trim_start_matches([' ', '\t']);
        anyhow::ensure!(
            !scalar.starts_with(['|', '>', '&', '*', '!']),
            "Unsupported property"
        );
        let spaces = rest
            .get(..rest.len().saturating_sub(scalar.len()))
            .context("spacing")?;
        let comment = scalar.match_indices('#').find_map(|(i, _)| {
            let head = scalar.get(..i)?;
            (head.is_empty()
                || (head.ends_with(char::is_whitespace)
                    && yaml_serde::from_str::<Json>(head).is_ok()))
            .then_some(i)
        });
        let token = scalar
            .get(..comment.unwrap_or(scalar.len()))
            .context("value")?
            .trim_end();
        let suffix = scalar.get(token.len()..).context("comment")?;
        if let Some(new) = new {
            let pad = if spaces.is_empty() { " " } else { spaces };
            let gap = if suffix.starts_with('#') { " " } else { "" };
            write!(output, "{name}:{pad}{new}{gap}{suffix}")?;
        } else if comment.is_some() {
            output.push_str(suffix);
        }
    }
    anyhow::ensure!(found, "Unsupported property layout");
    Ok(output)
}

#[cfg(test)]
mod patch_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_the_requested_scalar_changes() {
        let before = "\u{feff}---\r\n# head\r\ntags: [x,y]\r\n'rating':  3.50  # keep\r\n---\r\n\r\nBody 📝\n";
        assert_eq!(
            patch_property(before, "rating", Some(&json!(3.5)), Some(&json!(8))).unwrap(),
            before.replace("3.50", "8")
        );
        let quotes = "---\nx: 'a # b' # note\n---\n";
        assert_eq!(
            patch_property(quotes, "x", Some(&json!("a # b")), Some(&json!("1"))).unwrap(),
            "---\nx: \"1\" # note\n---\n"
        );
        assert_eq!(
            patch_property(quotes, "x", Some(&json!("a # b")), None).unwrap(),
            "---\n # note\n---\n"
        );
        assert_eq!(
            patch_property("---\nx: 1\n---\ntext", "x", Some(&json!(1)), None).unwrap(),
            "text"
        );
        assert_eq!(
            patch_property("body\r\n", "x", None, Some(&json!("yes\n---"))).unwrap(),
            "---\r\n\"x\": \"yes\\n---\"\r\n---\r\nbody\r\n"
        );
    }
    #[test]
    fn never_guess_a_replacement_range() {
        for yaml in [
            "x: 2",
            "x: 1\nx: 1",
            "{x: 1}",
            "x: [",
            "x: &id 1\ny: *id",
            "x: |\n  a",
        ] {
            assert!(
                patch_property(
                    &format!("---\n{yaml}\n---\n"),
                    "x",
                    Some(&json!(1)),
                    Some(&json!(3))
                )
                .is_err(),
                "{yaml}"
            );
        }
        assert!(patch_property("---\nx: 1", "x", None, Some(&json!(3))).is_err());
    }
}
