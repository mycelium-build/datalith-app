//! Search a tree by title, breaking ties by path. The caller selects the searchable entries.
#[must_use]
pub fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let classes = icu_normalizer::properties::CanonicalCombiningClassMap::new();
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize_iter(text.chars())
        .filter(|&ch| classes.get_u8(ch) == 0)
        .flat_map(char::to_lowercase)
        .collect()
}

fn rank(name: &str, needle: &str) -> Option<u8> {
    if name.starts_with(needle) {
        Some(0)
    } else if !name.contains(needle) {
        None
    } else if name.char_indices().any(|(i, c)| {
        !c.is_alphanumeric()
            && name
                .get(i.saturating_add(c.len_utf8())..)
                .is_some_and(|tail| tail.starts_with(needle))
    }) {
        Some(1)
    } else {
        Some(2)
    }
}

/// Search the current file tree without waiting for the text index.
#[must_use]
pub fn search_names<T: Clone>(
    entries: &[T],
    query: &str,
    name_and_path: impl Fn(&T) -> Option<(&str, &str)>,
) -> Vec<T> {
    let needle = folded(query.trim());
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for file in entries {
        let Some((title, path)) = name_and_path(file) else {
            continue;
        };
        let name = folded(title);
        if let Some(rank) = rank(&name, &needle) {
            matches.push((rank, name, path, file));
        }
    }
    matches.sort_unstable_by(|a, b| (a.0, &a.1, a.2).cmp(&(b.0, &b.1, b.2)));
    matches
        .into_iter()
        .map(|(_, _, _, file)| file.clone())
        .collect()
}

/// Sort once per tree. A result refers to positions in that exact snapshot.
pub struct NameIndex(Vec<(String, u32)>);

impl NameIndex {
    #[must_use]
    pub fn new<T>(entries: &[T], name_and_path: impl Fn(&T) -> Option<(&str, &str)>) -> Self {
        let mut names: Vec<_> = (0u32..)
            .zip(entries)
            .filter_map(|(index, file)| {
                let (title, path) = name_and_path(file)?;
                Some((folded(title), path, index))
            })
            .collect();
        names.sort_unstable();
        Self(names.into_iter().map(|(name, _, i)| (name, i)).collect())
    }

    #[must_use]
    pub fn find(&self, query: &str) -> Vec<u32> {
        let needle = folded(query.trim());
        let mut start = Vec::new();
        let mut word = Vec::new();
        let mut rest = Vec::new();
        if !needle.is_empty() {
            for (name, index) in &self.0 {
                match rank(name, &needle) {
                    Some(0) => start.push(*index),
                    Some(1) => word.push(*index),
                    Some(_) => rest.push(*index),
                    None => {}
                }
            }
        }
        start.extend(word);
        start.extend(rest);
        start
    }
}
