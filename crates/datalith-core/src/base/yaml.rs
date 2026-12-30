//! Contextual completions for an unfinished Base definition.
use std::collections::HashSet;

struct Line<'a> {
    indent: usize,
    dash: bool,
    text: &'a str,
    key: Option<&'a str>,
    value: &'a str,
}

impl<'a> Line<'a> {
    fn new(raw: &'a str) -> Self {
        let raw = raw.trim_end_matches('\r');
        let rest = raw.trim_start_matches(' ');
        let indent = raw.len().saturating_sub(rest.len());
        let dash = rest == "-" || rest.starts_with("- ");
        let text = if dash {
            rest.get(2..).unwrap_or_default()
        } else {
            rest
        };
        let pair = text.split_once(':').filter(|(key, value)| {
            !key.is_empty()
                && !key.starts_with(char::is_whitespace)
                && !key.contains(['#', '"', '\''])
                && (value.is_empty() || value.starts_with(char::is_whitespace))
        });
        Self {
            indent,
            dash,
            text,
            key: pair.map(|(key, _)| key),
            value: pair.map_or("", |(_, v)| v.trim_start()),
        }
    }

    const fn depth(&self) -> usize {
        self.indent.saturating_add(if self.dash { 2 } else { 0 })
    }

    fn blank(&self) -> bool {
        self.text.is_empty() || self.text.starts_with('#')
    }

    fn parent<'b>(&self, previous: &[Line<'b>]) -> &'b str {
        let mut depth = self.depth();
        if depth == 0 {
            return "root";
        }
        for line in previous.iter().rev() {
            if line.depth() >= depth || (!line.value.is_empty() && !line.value.starts_with('#')) {
                continue;
            }
            if let Some(key) = line.key {
                if key == "order" || !keys(key).is_empty() {
                    return key;
                }
                depth = line.depth();
            }
        }
        ""
    }

    fn used<'b>(
        &self,
        lines: impl Iterator<Item = &'b Self>,
        forward: bool,
        used: &mut HashSet<&'a str>,
    ) where
        'a: 'b,
    {
        for line in lines.filter(|line| !line.blank()) {
            if line.depth() < self.depth() || (forward && line.dash && line.depth() == self.depth())
            {
                break;
            }
            if line.depth() != self.depth() {
                continue;
            }
            used.extend(line.key);
            if line.dash {
                break;
            }
        }
    }
}

/// Zero-based line of a view, ignoring nested list items.
#[must_use]
pub fn view_line(source: &str, index: usize) -> usize {
    let mut lines = source.split('\n').enumerate();
    if !lines.any(|(_, line)| line.starts_with("views:")) {
        return 0;
    }
    let mut level = None;
    lines
        .map(|(i, raw)| (i, Line::new(raw)))
        .filter(|(_, line)| !line.blank())
        .take_while(|(_, line)| line.dash || line.indent > 0)
        .filter(|(_, line)| line.dash && *level.get_or_insert_with(|| line.depth()) == line.depth())
        .nth(index)
        .map_or(0, |(i, _)| i)
}

/// Prefix for the next line, or None to outdent an empty list item.
#[must_use]
pub fn continuation(before_cursor: &str) -> Option<String> {
    let line = Line::new(before_cursor);
    if line.dash && line.text.is_empty() {
        return None;
    }
    if let Some(key) = line.key
        && line.value.is_empty()
    {
        let dash = if matches!(key, "views" | "order" | "sort" | "and" | "or") {
            "- "
        } else {
            ""
        };
        return Some(format!(
            "{}{dash}",
            " ".repeat(line.depth().saturating_add(2))
        ));
    }
    if line.dash && line.key.is_none() {
        return Some(format!("{}- ", " ".repeat(line.indent)));
    }
    Some(" ".repeat(line.depth()))
}

fn keys(parent: &str) -> &'static str {
    match parent {
        "root" => "filters formulas summaries properties views",
        "views" => {
            "type name filters limit order sort groupBy summaries markers indentProperties separators rowHeight image imageFit imageAspectRatio cardSize bodyHeight columnWidth display physics classes"
        }
        "sort" | "groupBy" => "property direction",
        "properties" => "displayName",
        "filters" => "and or not",
        _ => "",
    }
}

fn values(key: &str) -> &'static [&'static str] {
    match key {
        "type" => &["table", "list", "cards", "kanban", "graph"],
        "direction" => &["ASC", "DESC"],
        "markers" => &["bullets", "numbers", "none"],
        "rowHeight" => &["short", "medium", "tall", "extra tall"],
        "imageFit" => &["cover", "contain"],
        "indentProperties" => &["true", "false"],
        _ => &[],
    }
}

const FILE_PROPERTIES: [&str; 7] = [
    "file.name",
    "file.tags",
    "file.links",
    "file.backlinks",
    "file.mtime",
    "file.ctime",
    "file.size",
];

/// Return the prefix to replace and up to twelve choices at a UTF-8 byte boundary.
#[must_use]
pub fn suggestions<'a>(
    source: &'a str,
    cursor: usize,
    properties: &[String],
) -> (&'a str, Vec<String>) {
    let Some(before) = source.get(..cursor) else {
        return ("", vec![]);
    };
    if source
        .get(cursor..)
        .is_none_or(|tail| !tail.is_empty() && !tail.starts_with(['\r', '\n']))
        || before.ends_with('\r')
    {
        return ("", vec![]);
    }
    let lines: Vec<_> = source.split('\n').map(Line::new).collect();
    let index = before.matches('\n').count();
    let (previous, tail) = lines.split_at(index);
    let Some((line, following)) = tail.split_first() else {
        return ("", vec![]);
    };
    let parent = line.parent(previous);
    let prefix = if line.key.is_some() {
        line.value
    } else {
        line.text
    };
    let needle = prefix.to_lowercase();
    let matches = |s: &str| s != prefix && s.to_lowercase().starts_with(&needle);
    if line.text.starts_with('#')
        || (line.key.is_some() && (parent == "properties" || !line.text.contains(": ")))
    {
        return ("", vec![]);
    }
    let choices = if matches!(line.key, Some("property" | "image"))
        || (line.key.is_none() && parent == "order" && line.dash)
    {
        let mut seen = HashSet::new();
        properties
            .iter()
            .map(String::as_str)
            .chain(FILE_PROPERTIES)
            .filter(|s| matches(s) && seen.insert(*s))
            .take(12)
            .map(str::to_owned)
            .collect()
    } else if let Some(key) = line.key {
        values(key)
            .iter()
            .copied()
            .filter(|s| matches(s))
            .take(12)
            .map(str::to_owned)
            .collect()
    } else {
        let mut used = HashSet::new();
        if !line.dash {
            line.used(previous.iter().rev(), false, &mut used);
        }
        line.used(following.iter(), true, &mut used);
        keys(parent)
            .split_whitespace()
            .filter(|key| !used.contains(key))
            .map(|key| format!("{key}: "))
            .filter(|s| matches(s))
            .take(12)
            .collect()
    };
    (prefix, choices)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_uses_the_container_and_the_authored_prefix() {
        let properties = ["Poster", "Portée", "file.name", "Color"].map(str::to_owned);
        for (marked, expected) in [
            (
                "views:\n  - type: cards\n    image: Po|",
                vec!["Poster", "Portée"],
            ),
            (
                "views:\r\n  - type: cards\r\n    image: port|\r\n",
                vec!["Portée"],
            ),
            ("views:\n  - imageFit: c|", vec!["cover", "contain"]),
            ("views:\n  - type: t|", vec!["table"]),
            (
                "views:\n  - sort:\n      - property: po|",
                vec!["Poster", "Portée"],
            ),
            ("views:\n  - order:\n      - file.n|", vec!["file.name"]),
            (
                "views:\n  - type: cards\n    im|\n    imageFit: cover",
                vec!["image: ", "imageAspectRatio: "],
            ),
            ("views:\n  - type: table\n  - ty|", vec!["type: "]),
            ("properties:\n  image: |", vec![]),
            ("views:\n  - image: |Poster", vec![]),
            ("views:\n  - image: Poster|", vec![]),
            ("views:\n  - # image: |", vec![]),
            ("views:\n  - image: file.n|", vec!["file.name"]),
        ] {
            let (before, after) = marked.split_once('|').unwrap();
            let source = format!("{before}{after}");
            let (_, words) = suggestions(&source, before.len(), &properties);
            assert_eq!(words, expected, "{marked}");
        }
        let source = "views:\n  - image: ";
        let (prefix, words) = suggestions(source, source.len(), &properties);
        assert_eq!(prefix, "");
        assert_eq!(words.first().unwrap(), "Poster");
        assert!(!words.iter().any(|word| word == "cover"));
        let many: Vec<_> = (0..20).map(|i| format!("column{i}")).collect();
        assert_eq!(suggestions(source, source.len(), &many).1.len(), 12);
    }
    #[test]
    fn view_and_continuation_follow_the_same_indentation() {
        use super::{continuation, view_line};
        let text = "views:\r\n  - type: cards\r\n    order:\r\n      - title\r\n  - type: list";
        assert_eq!(view_line(text, 1), 4);
        for (line, result) in [
            ("views:", Some("  - ")),
            ("  - type: list", Some("    ")),
            ("    order:", Some("      - ")),
            ("      - title", Some("      - ")),
            ("      - ", None),
        ] {
            assert_eq!(continuation(line).as_deref(), result);
        }
    }
}
