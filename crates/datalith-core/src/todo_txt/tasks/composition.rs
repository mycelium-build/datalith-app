/// The picker supplies the project or context marker separately.
#[must_use]
pub fn task_tag_slug(query: &str) -> String {
    query
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '+' | '@'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

#[test]
fn tag_names_keep_accents_and_internal_punctuation() {
    for (query, expected) in [
        ("  +@Été  à\tParis ", "Été-à-Paris"),
        (" @ +  Cafe\u{301}\u{a0}C++ ", "Cafe\u{301}-C++"),
        ("++@ @ ", ""),
        ("", ""),
        ("@à-la-maison", "à-la-maison"),
    ] {
        assert_eq!(task_tag_slug(query), expected);
    }
}
