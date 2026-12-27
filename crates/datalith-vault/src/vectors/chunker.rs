//! Hierarchical Markdown-aware chunking for semantic search.
//!
//! Splits notes in priority order:
//! 1. Markdown headings (`#`–`######`, preserving heading breadcrumb context)
//! 2. Paragraphs (blank lines)
//! 3. Lines
//! 4. Sentences
//! 5. Word / UTF-8 character boundary fallback

use datalith_core::markdown::{extract_frontmatter, extract_signal_metadata};

/// Default maximum chunk size in characters.
pub const DEFAULT_CHUNK_SIZE: usize = 2000;
/// Default trailing character overlap carried into the next chunk.
pub const DEFAULT_CHUNK_OVERLAP: usize = 200;
/// Minimum allowed chunk size in characters.
pub const MIN_CHUNK_SIZE: usize = 200;
/// Maximum allowed chunk size in characters.
pub const MAX_CHUNK_SIZE: usize = 32_000;

/// Chunking parameters persisted per vector database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkConfig {
    /// Target maximum chunk length in characters.
    pub chunk_size: usize,
    /// Trailing characters carried from the previous chunk within the same section.
    pub chunk_overlap: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            chunk_size: DEFAULT_CHUNK_SIZE,
            chunk_overlap: DEFAULT_CHUNK_OVERLAP,
        }
    }
}

impl ChunkConfig {
    /// Create a normalized chunk config with overlap bounded below `chunk_size / 2`.
    #[must_use]
    pub fn normalized(chunk_size: usize, chunk_overlap: usize) -> Self {
        let size = chunk_size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE);
        let max_overlap = size / 2;
        Self {
            chunk_size: size,
            chunk_overlap: chunk_overlap.min(max_overlap),
        }
    }
}

/// One chunk extracted from a note, ready for embedding and snippet display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChunk {
    /// Zero-based position of this chunk inside the note.
    pub chunk_index: usize,
    /// Heading breadcrumb active for this chunk (e.g. `"Setup > Local"`), empty at top level.
    pub heading: String,
    /// Clean chunk excerpt stored for display snippets.
    pub content: String,
    /// Full contextualized text sent to the embedding model (title + heading + content).
    pub embed_text: String,
    /// Inclusive character offset in the frontmatter-stripped body.
    pub char_start: usize,
    /// Exclusive character offset in the frontmatter-stripped body.
    pub char_end: usize,
}

/// Split a note into contextualized chunks according to `config`.
///
/// Topic-relevant frontmatter properties (`tags`, `aliases`, `category`, `hub`, etc.)
/// extracted via [`extract_signal_metadata`] are prepended to each chunk's `embed_text`,
/// while housekeeping properties (e.g. `status`, dates) are omitted.
#[must_use]
pub fn chunk_note(display_name: &str, content: &str, config: &ChunkConfig) -> Vec<NoteChunk> {
    let config = ChunkConfig::normalized(config.chunk_size, config.chunk_overlap);
    let (frontmatter, raw_body) = extract_frontmatter(content);
    let metadata = frontmatter
        .as_deref()
        .map_or_default(extract_signal_metadata);
    let body = raw_body.trim();
    if body.is_empty() {
        let title = display_name.trim();
        if title.is_empty() && metadata.is_empty() {
            return Vec::new();
        }
        let embed_text = build_embed_text(display_name, &metadata, "", "");
        let content_preview = if title.is_empty() {
            embed_text.clone()
        } else {
            title.to_string()
        };
        return vec![NoteChunk {
            chunk_index: 0,
            heading: String::new(),
            content: content_preview,
            embed_text,
            char_start: 0,
            char_end: 0,
        }];
    }

    let sections = split_heading_sections(body);
    let mut chunks = Vec::new();
    for section in sections {
        let section_text = section.text.trim();
        if section_text.is_empty() {
            continue;
        }
        let pieces = split_hierarchically(section_text, config.chunk_size);
        let packed = pack_pieces(&pieces, config.chunk_size, config.chunk_overlap);
        let mut cursor = section.char_start;
        for text in packed {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let char_len = trimmed.chars().count();
            let char_start = cursor;
            let char_end = cursor.saturating_add(char_len);
            cursor = char_end;
            let embed_text = build_embed_text(display_name, &metadata, &section.heading, trimmed);
            chunks.push(NoteChunk {
                chunk_index: chunks.len(),
                heading: section.heading.clone(),
                content: trimmed.to_string(),
                embed_text,
                char_start,
                char_end,
            });
        }
    }
    chunks
}

fn build_embed_text(
    display_name: &str,
    metadata: &[(String, String)],
    heading: &str,
    content: &str,
) -> String {
    let mut out = String::new();
    let title = display_name.trim();
    if !title.is_empty() {
        out.push_str(title);
    }
    for (key, value) in metadata {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(key);
        out.push_str(": ");
        out.push_str(value);
    }
    if !heading.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(heading);
    }
    if !content.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(content);
    }
    out
}

struct HeadingSection {
    heading: String,
    text: String,
    char_start: usize,
}

/// Split `body` at ATX Markdown headings (`#`..`######`) outside fenced code blocks,
/// maintaining a breadcrumb of active parent headings.
fn split_heading_sections(body: &str) -> Vec<HeadingSection> {
    let mut sections = Vec::new();
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut current_heading = String::new();
    let mut current_text = String::new();
    let mut current_start: usize = 0;
    let mut char_offset: usize = 0;
    let mut in_fence = false;

    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some((level, title)) = parse_atx_heading(trimmed) {
            if !current_text.trim().is_empty() {
                sections.push(HeadingSection {
                    heading: current_heading.clone(),
                    text: std::mem::take(&mut current_text),
                    char_start: current_start,
                });
            }
            while heading_stack
                .last()
                .is_some_and(|(parent_level, _)| *parent_level >= level)
            {
                heading_stack.pop();
            }
            heading_stack.push((level, title.to_string()));
            current_heading = heading_stack
                .iter()
                .map(|(_, title)| title.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            current_start = char_offset;
        } else {
            if current_text.is_empty() {
                current_start = char_offset;
            }
            current_text.push_str(line);
        }
        char_offset = char_offset.saturating_add(line.chars().count());
    }

    if !current_text.trim().is_empty() {
        sections.push(HeadingSection {
            heading: current_heading,
            text: current_text,
            char_start: current_start,
        });
    } else if sections.is_empty() && !current_heading.is_empty() {
        sections.push(HeadingSection {
            heading: current_heading.clone(),
            text: current_heading,
            char_start: 0,
        });
    }
    sections
}

fn parse_atx_heading(trimmed_line: &str) -> Option<(usize, &str)> {
    let hashes = trimmed_line
        .bytes()
        .take_while(|byte| *byte == b'#')
        .count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed_line.get(hashes..)?;
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    (!title.is_empty()).then_some((hashes, title))
}

/// Recursively split `text` into atomic units at most `max_chars` long:
/// paragraphs -> lines -> sentences -> words/chars.
fn split_hierarchically(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }
    let mut units = Vec::new();
    for paragraph in split_paragraphs(text) {
        if paragraph.chars().count() <= max_chars {
            units.push(paragraph);
            continue;
        }
        for line in split_lines(&paragraph) {
            if line.chars().count() <= max_chars {
                units.push(line);
                continue;
            }
            for sentence in split_sentences(&line) {
                if sentence.chars().count() <= max_chars {
                    units.push(sentence);
                } else {
                    units.extend(split_words_or_chars(&sentence, max_chars));
                }
            }
        }
    }
    units
}

fn split_paragraphs(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n");
    normalized
        .split("\n\n")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        current.push(ch);
        let is_terminator = matches!(ch, '.' | '!' | '?');
        let next_is_space = chars.peek().is_some_and(|next| next.is_whitespace());
        if is_terminator && next_is_space {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                sentences.push(trimmed.to_string());
            }
            current.clear();
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        sentences.push(trimmed.to_string());
    }
    sentences
}

fn split_words_or_chars(text: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_len: usize = 0;

    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if word_len > max_chars {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
                current_len = 0;
            }
            let mut piece = String::new();
            let mut piece_len: usize = 0;
            for ch in word.chars() {
                if piece_len >= max_chars {
                    out.push(std::mem::take(&mut piece));
                    piece_len = 0;
                }
                piece.push(ch);
                piece_len = piece_len.saturating_add(1);
            }
            if !piece.is_empty() {
                out.push(piece);
            }
            continue;
        }
        let needed = if current.is_empty() {
            word_len
        } else {
            current_len.saturating_add(1).saturating_add(word_len)
        };
        if needed > max_chars && !current.is_empty() {
            out.push(std::mem::take(&mut current));
            current_len = 0;
        }
        if !current.is_empty() {
            current.push(' ');
            current_len = current_len.saturating_add(1);
        }
        current.push_str(word);
        current_len = current_len.saturating_add(word_len);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Pack ordered pieces into chunks up to `max_chars`,
/// prepending up to `overlap` trailing characters from the previous chunk when starting a new one.
fn pack_pieces(pieces: &[String], max_chars: usize, overlap: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len: usize = 0;

    for piece in pieces {
        let piece_len = piece.chars().count();
        if current.is_empty() {
            current.push_str(piece);
            current_len = piece_len;
            continue;
        }
        let separator_len = 2; // "\n\n"
        if current_len
            .saturating_add(separator_len)
            .saturating_add(piece_len)
            <= max_chars
        {
            current.push_str("\n\n");
            current.push_str(piece);
            current_len = current_len
                .saturating_add(separator_len)
                .saturating_add(piece_len);
            continue;
        }

        let finished = std::mem::take(&mut current);
        let tail = trailing_overlap(&finished, overlap);
        chunks.push(finished);

        if !tail.is_empty()
            && tail
                .chars()
                .count()
                .saturating_add(1)
                .saturating_add(piece_len)
                <= max_chars
        {
            current.push_str(&tail);
            current.push(' ');
            current.push_str(piece);
            current_len = current.chars().count();
        } else {
            current.push_str(piece);
            current_len = piece_len;
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Take up to `overlap` trailing characters from `text`, snapped forward to a word boundary.
fn trailing_overlap(text: &str, overlap: usize) -> String {
    if overlap == 0 {
        return String::new();
    }
    let total = text.chars().count();
    if total <= overlap {
        return text.trim().to_string();
    }
    let skip = total.saturating_sub(overlap);
    let tail: String = text.chars().skip(skip).collect();
    if let Some(pos) = tail.find(char::is_whitespace) {
        let after = tail.get(pos..).unwrap_or_default().trim();
        if !after.is_empty() {
            return after.to_string();
        }
    }
    tail.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_signal_frontmatter_and_excludes_housekeeping() {
        let md =
            "---\ntags: [rust, ai]\nstatus: to sort\ncategory: guide\n---\n\n# Intro\n\nBody text.";
        let chunks = chunk_note("Note", md, &ChunkConfig::default());
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "Body text.");
        assert!(chunks[0].embed_text.contains("tags: rust, ai"));
        assert!(chunks[0].embed_text.contains("category: guide"));
        assert!(!chunks[0].embed_text.contains("to sort"));
    }

    #[test]
    fn splits_by_headings_and_tracks_breadcrumbs() {
        let md =
            "# Top\n\nIntro.\n\n## Child\n\nDetails.\n\n### Deep\n\nMore.\n\n## Sibling\n\nEnd.";
        let chunks = chunk_note("Guide", md, &ChunkConfig::default());
        let headings: Vec<&str> = chunks.iter().map(|chunk| chunk.heading.as_str()).collect();
        assert_eq!(
            headings,
            vec!["Top", "Top > Child", "Top > Child > Deep", "Top > Sibling"]
        );
        assert!(chunks[1].embed_text.starts_with("Guide\nTop > Child\n\n"));
    }

    #[test]
    fn ignores_headings_inside_fenced_code_blocks() {
        let md = "# Code\n\n```sh\n# not a heading\necho hi\n```\n";
        let chunks = chunk_note("Shell", md, &ChunkConfig::default());
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].heading, "Code");
        assert!(chunks[0].content.contains("# not a heading"));
    }

    #[test]
    fn falls_back_from_paragraphs_to_lines_to_sentences_and_respects_size() {
        let long_sentence = "Alpha beta gamma delta. ".repeat(30);
        let config = ChunkConfig::normalized(220, 40);
        let chunks = chunk_note("Long", &long_sentence, &config);
        assert!(chunks.len() > 2);
        for chunk in &chunks {
            assert!(
                chunk.content.chars().count() <= 220,
                "chunk too long: {}",
                chunk.content.chars().count()
            );
        }
    }

    #[test]
    fn unicode_single_token_splits_safely_without_panicking() {
        let emojis = "🦀".repeat(500);
        let config = ChunkConfig::normalized(200, 20);
        let chunks = chunk_note("Unicode", &emojis, &config);
        assert!(chunks.len() >= 3);
        for chunk in &chunks {
            assert!(chunk.content.chars().count() <= 200);
        }
    }

    #[test]
    fn empty_or_frontmatter_only_note_embeds_display_name() {
        let md = "---\nstatus: draft\n---\n";
        let chunks = chunk_note("Inbox Note", md, &ChunkConfig::default());
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "Inbox Note");
    }
}
