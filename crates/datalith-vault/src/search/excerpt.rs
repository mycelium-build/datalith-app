//! Snippets are often flattened or cut through a link. Keep the original for
//! navigation and derive display text and byte ranges together.
use super::names::folded;
use std::ops::Range;

fn without_metadata(text: &str) -> &str {
    let Some(header) = text.strip_prefix("--- ").filter(|rest| {
        rest.split_whitespace()
            .next()
            .is_some_and(|key| key.ends_with(':'))
    }) else {
        return text;
    };
    header.split_once(" --- ").map_or_else(
        || if header.ends_with(" ---") { "" } else { text },
        |(_, body)| body,
    )
}

fn view_names(text: &str) -> String {
    let mut names = Vec::new();
    let mut words = text.split_whitespace();
    while let Some(word) = words.next() {
        if word != "name:" {
            continue;
        }
        let mut name = Vec::new();
        for part in words.clone() {
            if part == "-" || part.ends_with(':') {
                break;
            }
            name.push(part);
        }
        let name = name
            .join(" ")
            .trim_end_matches('…')
            .trim_matches(['"', '\''])
            .to_owned();
        if !name.is_empty() {
            names.push(name);
        }
    }
    names.join(" · ")
}

fn dimensions(label: &str) -> bool {
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    label
        .split_once('x')
        .map_or_else(|| number(label), |(x, y)| number(x) && number(y))
}

fn link<'a>(input: &'a str, terms: &[String], out: &mut String) -> Option<&'a str> {
    let clipped = input.starts_with('…');
    let image = input.starts_with('!');
    let start = input.strip_prefix('!').unwrap_or(input);
    let wiki = start.starts_with("[[");
    let inner = if clipped {
        start
    } else if wiki {
        start.strip_prefix("[[")?
    } else {
        start.strip_prefix('[')?
    };
    let Some((label, tail)) = inner.split_once(']') else {
        if (image || wiki) && inner.ends_with('…') {
            out.push_str(inner);
            return Some("");
        }
        return None;
    };
    if label.contains('[') {
        return None;
    }
    let (shown, target, rest) =
        if let Some(rest) = tail.strip_prefix(']').filter(|_| wiki || clipped) {
            let (target, shown) = label.split_once('|').unwrap_or(("", label));
            if image && !target.is_empty() && dimensions(shown) {
                return Some(rest);
            }
            (shown, target, rest)
        } else {
            let destination = tail.strip_prefix('(')?;
            let (target, rest) = destination
                .split_once(')')
                .or_else(|| destination.strip_suffix('…').map(|s| (s, "…")))?;
            // A flattened quote marker after an image belongs to the next line.
            let rest = rest
                .strip_prefix(" >")
                .filter(|tail| (image || clipped) && tail.starts_with(' '))
                .unwrap_or(rest);
            (label, target, rest)
        };
    out.push_str(shown);
    if !target.is_empty() && !terms.is_empty() {
        let destination = folded(target);
        let label = folded(shown);
        if terms
            .iter()
            .any(|term| destination.contains(term) && !label.contains(term))
        {
            out.push(' ');
            out.push_str(target);
        }
    }
    Some(rest)
}

fn emphasis(input: &str) -> Option<(&str, &str)> {
    let marker = ["**", "__", "~~", "``", "`"]
        .into_iter()
        .find(|m| input.starts_with(m))?;
    let (body, rest) = input.strip_prefix(marker)?.split_once(marker)?;
    if body.is_empty() || body.trim() != body || rest.starts_with(char::is_alphanumeric) {
        return None;
    }
    Some((body, rest))
}

fn inline(mut text: &str, terms: &[String]) -> String {
    let mut out = String::new();
    while let Some(ch) = text.chars().next() {
        if (matches!(ch, '!' | '[') || (ch == '…' && out.is_empty()))
            && let Some(rest) = link(text, terms, &mut out)
        {
            text = rest;
        } else if !out.ends_with(char::is_alphanumeric)
            && let Some((body, rest)) = emphasis(text)
        {
            out.push_str(body);
            text = rest;
        } else {
            out.push(ch);
            text = text.get(ch.len_utf8()..).unwrap_or_default();
        }
    }
    out
}

fn is_date(word: &str) -> bool {
    word.len() == 10
        && word.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 4 | 7) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn task_body(words: &[&str], first: bool) -> Option<usize> {
    let mut rest = words;
    if let ["x", tail @ ..] = rest {
        rest = tail;
    }
    if let [priority, tail @ ..] = rest
        && matches!(priority.as_bytes(), [b'(', b'A'..=b'Z', b')'])
    {
        rest = tail;
    }
    if !first && rest.len() == words.len() {
        return None;
    }
    let count = rest.iter().take(2).take_while(|word| is_date(word)).count();
    (count > 0 && rest.len() > count)
        .then(|| words.len().saturating_sub(rest.len()).saturating_add(count))
}

fn clean_words(text: &str, task: bool) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    let mut rest = words.as_slice();
    let mut result = Vec::new();
    while let [word, tail @ ..] = rest {
        let first = rest.len() == words.len();
        if task && let Some(skip) = task_body(rest, first) {
            if !first {
                result.push("·");
            }
            rest = rest.get(skip..).unwrap_or_default();
            continue;
        }
        rest = tail;
        if matches!(*word, "-" | "*")
            && let ["[x]" | "[X]", after @ ..] = tail
        {
            rest = after;
            continue;
        }
        if matches!(*word, "-" | "*")
            && let ["[", "]", after @ ..] = tail
        {
            rest = after;
            continue;
        }
        let heading = word.len() <= 6 && word.bytes().all(|b| b == b'#');
        let marker = first && (matches!(*word, ">" | "-" | "*") || word.starts_with("```"));
        if tail.is_empty() || !(marker || heading) {
            result.push(*word);
        }
    }
    result.join(" ")
}

fn markdown(text: &str, task: bool, terms: &[String]) -> String {
    let words = inline(text, terms);
    let body = clean_words(&words, task);
    if body.matches('|').count() < 2 {
        return body;
    }
    body.split('|')
        .map(str::trim)
        .filter(|cell| {
            let dashes = cell.trim_matches(':');
            !(cell.is_empty() || dashes.len() >= 2 && dashes.bytes().all(|b| b == b'-'))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Map folded byte positions back to the original scalars, including any
/// trailing combining marks which disappeared during folding.
fn highlights(text: &str, needles: &[String]) -> Vec<Range<usize>> {
    let mut plain = String::new();
    let mut positions = Vec::new();
    for (index, ch) in text.char_indices() {
        if ch.is_ascii() {
            positions.push(index);
            plain.push(ch.to_ascii_lowercase());
        } else {
            let part = folded(ch.encode_utf8(&mut [0; 4]));
            positions.extend(std::iter::repeat_n(index, part.len()));
            plain.push_str(&part);
        }
    }
    positions.push(text.len());
    let mut ranges = Vec::new();
    for needle in needles {
        for (start, _) in plain.match_indices(needle) {
            if let (Some(&from), Some(&to)) = (
                positions.get(start),
                positions.get(start.saturating_add(needle.len())),
            ) {
                ranges.push(from..to);
            }
        }
    }
    ranges.sort_unstable_by_key(|r| r.start);
    ranges.dedup_by(|later, earlier| {
        if later.start >= earlier.end {
            return false;
        }
        earlier.end = earlier.end.max(later.end);
        true
    });
    ranges
}

#[must_use]
pub fn readable(raw: &str, icon: &str, terms: &[String]) -> (String, Vec<Range<usize>>) {
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let body = without_metadata(&normalized);
    let needles: Vec<_> = terms
        .iter()
        .map(|term| folded(term.trim()))
        .filter(|term| !term.is_empty())
        .collect();
    let mut text = if icon == "base" {
        view_names(body)
    } else {
        String::new()
    };
    if text.is_empty() {
        text = markdown(body, icon == "todo", &needles);
    }
    if needles.is_empty() {
        return (text, Vec::new());
    }
    let mut plain = folded(&text);
    for term in terms {
        let term = term.trim();
        let needle = folded(term);
        if !plain.contains(&needle) {
            plain.push(' ');
            plain.push_str(&needle);
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str(term);
        }
    }
    let ranges = highlights(&text, &needles);
    (text, ranges)
}

#[cfg(test)]
mod tests {
    use super::readable;

    #[test]
    fn clipped_and_flattened_markdown_preserves_values() {
        for (raw, expected) in [
            (
                "…The orchard in June](Orchard%20in%20June.png) > Water",
                "…The orchard in June Water",
            ),
            (
                "look at [the forecast](https://example…",
                "look at the forecast…",
            ),
            ("![[photo.png|300]] légende ![[b.jpg|40x80]]", "légende"),
            (
                "…Balcon]], et la suite est dans [[Hiver]].",
                "…Balcon, et la suite est dans Hiver.",
            ),
            (
                "## Au jardin Voir [[Jardin]] et [[Basilic…",
                "Au jardin Voir Jardin et Basilic…",
            ),
            (
                "…devient lourd. ### Ce qui a marché - Tomates - Basilic",
                "…devient lourd. Ce qui a marché - Tomates - Basilic",
            ),
            (
                "…Fraise | 2 avril | 1,1 kg | | Basilic | 1 mai | ## Le potager ![Le potager…",
                "…Fraise · 2 avril · 1,1 kg · Basilic · 1 mai · Le potager Le potager…",
            ),
            ("| Rent | -120 |", "Rent · -120"),
            (
                "| Plante | Poids | |---|:--:| | Basilic | 0,3 kg |",
                "Plante · Poids · Basilic · 0,3 kg",
            ),
            ("A | B", "A | B"),
            (
                "  - [ ]\t**lire** \n__un livre__ ~~ou~~ `deux` [[path|ici]] ",
                "lire un livre ou deux ici",
            ),
            ("---\r\ntags: secret\r\n---\r\n# Visible", "Visible"),
            ("\t\n ", ""),
        ] {
            assert_eq!(readable(raw, "note", &[]).0, expected, "{raw}");
        }
        let literal = "speed > 30, 2**10, #budget, 3 * 12, Paris - Lyon --- break";
        assert_eq!(readable(literal, "note", &[]).0, literal);
    }

    #[test]
    fn task_prefixes_are_not_dates_inside_the_description() {
        let raw = "…téléphone (C) 2026-05-09 Prendre des tomates x 2026-06-02 2026-05-01 Fini";
        assert_eq!(
            readable(raw, "todo", &[]).0,
            "…téléphone · Prendre des tomates · Fini"
        );
        let dated = "(A) Call 2026-12-01 team about 2027-01-05 launch";
        assert_eq!(readable(dated, "todo", &[]).0, dated);
        assert_eq!(readable("2026-01-01 First", "todo", &[]).0, "First");
        assert_eq!(readable(raw, "note", &[]).0, raw);
    }

    #[test]
    fn base_views_fall_back_to_body_and_keep_hidden_terms_once() {
        let raw = "views: - type: table name: 'À lire' order: file - name: Landscape…";
        let (text, ranges) = readable(
            raw,
            "base",
            &["table".into(), "TABLE".into(), "a lire".into()],
        );
        assert_eq!(text, "À lire · Landscape · table");
        assert_eq!(
            ranges.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(),
            ["À lire", "table"]
        );
        assert_eq!(
            readable("filters: price > 2", "base", &[]).0,
            "filters: price > 2"
        );
    }

    #[test]
    fn matching_labels_do_not_repeat_the_destination() {
        let (text, ranges) = readable("[Café](cafe.md) [[Cafe|CAFÉ]]", "note", &["cafe".into()]);
        assert_eq!(text, "Café CAFÉ");
        assert_eq!(ranges.len(), 2);
    }

    #[test]
    fn destinations_and_removed_metadata_remain_searchable() {
        let raw = "--- tag: Soleil --- **More** [Park](https://fernway) [[Hiver|Winter]]";
        let terms = ["fernway", "hiver", "Soleil"].map(String::from);
        let (text, ranges) = readable(raw, "note", &terms);
        assert_eq!(text, "More Park https://fernway Winter Hiver · Soleil");
        assert_eq!(
            ranges.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(),
            ["fernway", "Hiver", "Soleil"]
        );
    }
}
