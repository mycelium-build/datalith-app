use std::path::PathBuf;

use crate::path::display_name;

#[derive(Clone)]
pub struct QuickSwitcherEntry {
    pub path: PathBuf,
    pub name: String,
    pub open: bool,
}

#[must_use]
pub fn collect_from_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<QuickSwitcherEntry> {
    let mut entries: Vec<QuickSwitcherEntry> = paths
        .into_iter()
        .map(|path| {
            let name = display_name(&path).to_string();
            QuickSwitcherEntry {
                path,
                name,
                open: false,
            }
        })
        .collect();
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries.dedup_by(|a, b| a.path == b.path);
    entries.sort_by_key(|a| a.name.to_lowercase());
    entries
}

fn without_case_or_accents(text: &str) -> String {
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&text.to_lowercase())
        .replace(|ch| matches!(ch, '\u{300}'..='\u{36f}'), "")
}

#[must_use]
pub fn filter(
    all_files: &[QuickSwitcherEntry],
    open_files: &[PathBuf],
    query: &str,
) -> Vec<QuickSwitcherEntry> {
    let query = query.trim();
    let mut results: Vec<QuickSwitcherEntry> = all_files.to_vec();
    for entry in &mut results {
        entry.open = open_files.contains(&entry.path);
    }
    if query.is_empty() {
        results.retain(|e| e.open);
    } else {
        let composed = |text: &str| {
            icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
                .normalize(&text.to_lowercase())
                .into_owned()
        };
        let accented_query = composed(query);
        let query = without_case_or_accents(query);
        results.retain(|e| without_case_or_accents(&e.name).contains(&query));
        results.sort_by_cached_key(|e| {
            let has_typed_accents = composed(&e.name).contains(&accented_query);
            (!e.open, !has_typed_accents, e.name.to_lowercase())
        });
    }
    results
}

#[must_use]
pub const fn nav_idx(down: bool, selected: Option<usize>, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match (down, selected) {
        (true, Some(i)) if i.saturating_add(1) < count => Some(i.saturating_add(1)),
        (true, _) => Some(0),
        (false, Some(i)) if i > 0 => Some(i.saturating_sub(1)),
        (false, _) => Some(count.saturating_sub(1)),
    }
}

#[test]
fn quick_switcher_ignores_case_and_accents() {
    let files = collect_from_paths(["École.md", "E\u{301}cole.md", "Cours.md"].map(PathBuf::from));
    for query in ["ecole", "ÉCOLE", "e\u{301}cole"] {
        assert_eq!(filter(&files, &[], query).len(), 2, "{query}");
    }
}

#[test]
fn quick_switcher_puts_names_with_the_typed_accents_first() {
    let files =
        collect_from_paths(["Bibliothèque.md", "Thé.md", "The\u{301}.md"].map(PathBuf::from));
    let names: Vec<_> = filter(&files, &[], "thé")
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["The\u{301}.md", "Thé.md", "Bibliothèque.md"]);
}
