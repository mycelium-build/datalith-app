use icu_normalizer::{DecomposingNormalizerBorrowed, properties::CanonicalCombiningClassMap};
use std::ops::Range;

// Record only whole source boundaries: matching half of ß or dropping a
// combining accent from the replaced span would corrupt the original text.
fn fold(text: &str, ignore_accents: bool) -> (String, Vec<(usize, usize)>) {
    let classes = CanonicalCombiningClassMap::new();
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    let mut folded = String::with_capacity(text.len());
    let mut boundaries = vec![(0, 0)];
    let mut chars = text.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch.is_ascii() && chars.peek().is_none_or(|&(_, c)| classes.get_u8(c) == 0) {
            folded.push(ch.to_ascii_uppercase());
        } else {
            let marks = std::iter::from_fn(|| {
                chars
                    .next_if(|&(_, c)| classes.get_u8(c) != 0)
                    .map(|(_, c)| c)
            });
            folded.extend(
                nfd.normalize_iter(std::iter::once(ch).chain(marks))
                    .filter(|&c| !ignore_accents || classes.get_u8(c) == 0)
                    .flat_map(char::to_lowercase)
                    .flat_map(char::to_uppercase),
            );
        }
        let offset = chars.peek().map_or(text.len(), |&(i, _)| i);
        boundaries.push((folded.len(), offset));
    }
    (folded, boundaries)
}

/// Non-overlapping literal matches, in original UTF-8 bytes.
#[must_use]
pub fn literal_matches(source: &str, query: &str, ignore_accents: bool) -> Vec<Range<usize>> {
    if query.is_empty() || source.is_empty() {
        return Vec::new();
    }
    if source.is_ascii() && query.is_ascii() {
        return source
            .to_ascii_lowercase()
            .match_indices(&query.to_ascii_lowercase())
            .map(|(start, value)| start..start.saturating_add(value.len()))
            .collect();
    }
    let (needle, _) = fold(query, ignore_accents);
    let mut matches = Vec::new();
    if needle.is_empty() {
        return matches;
    }
    let (text, boundaries) = fold(source, ignore_accents);
    let original = |at| {
        let index = boundaries.binary_search_by_key(&at, |&(key, _)| key).ok()?;
        boundaries.get(index).map(|&(_, offset)| offset)
    };
    let mut cursor = 0;
    while let Some(found) = text.get(cursor..).and_then(|tail| tail.find(&needle)) {
        let start = cursor.saturating_add(found);
        let end = start.saturating_add(needle.len());
        if let (Some(a), Some(b)) = (original(start), original(end)) {
            matches.push(a..b);
            cursor = end;
        } else {
            cursor = text.ceil_char_boundary(start.saturating_add(1));
        }
    }
    matches
}

#[must_use]
pub fn replace_all_literals(source: &str, query: &str, replacement: &str) -> String {
    let mut result = String::with_capacity(source.len());
    let mut previous = 0;
    for range in literal_matches(source, query, false) {
        result.push_str(source.get(previous..range.start).unwrap_or_default());
        result.push_str(replacement);
        previous = range.end;
    }
    result.push_str(source.get(previous..).unwrap_or_default());
    result
}

#[test]
fn literal_ranges_are_non_overlapping_and_never_split_case_expansions() {
    assert_eq!(literal_matches("aAaAa", "aa", false), [0..2, 2..4]);
    assert_eq!(
        literal_matches("abc", "", false),
        Vec::<Range<usize>>::new()
    );
    assert_eq!(literal_matches("", "abc", true), Vec::<Range<usize>>::new());
    assert_eq!(literal_matches("ß", "s", false), Vec::<Range<usize>>::new());
    assert_eq!(replace_all_literals("sß", "ss", "!"), "s!");
    assert_eq!(replace_all_literals("Straße Σςσ", "STRASSE", "a"), "a Σςσ");
    assert_eq!(replace_all_literals("Σςσ", "σ", "x"), "xxx");
}

#[test]
fn reader_can_ignore_accents_but_editor_replaces_whole_accented_sequences() {
    let text = "Été e\u{301}TE\u{301} ete";
    assert_eq!(literal_matches(text, "ete", true).len(), 3);
    assert_eq!(replace_all_literals(text, "été", "🍎"), "🍎 🍎 ete");
    assert_eq!(
        replace_all_literals(text, "ete", "x"),
        "Été e\u{301}TE\u{301} x"
    );
    assert_eq!(replace_all_literals("e\u{301}é", "e", ""), "e\u{301}é");
}

#[test]
fn replacement_is_literal_and_does_not_rescan_inserted_text() {
    assert_eq!(
        replace_all_literals(".*\r\n.*", ".*", "$1\\"),
        "$1\\\r\n$1\\"
    );
    assert_eq!(replace_all_literals("aaaaa", "aa", "aaa"), "aaaaaaa");
    assert_eq!(replace_all_literals("🍐🍏🍐", "🍐", ""), "🍏");
    assert_eq!(replace_all_literals("test", "", "x"), "test");
    assert_eq!(replace_all_literals("test", "missing", "x"), "test");
}
