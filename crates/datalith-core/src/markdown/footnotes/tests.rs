use crate::markdown::{
    MarkdownBlock as Block, MarkdownInline as Inline, parse_markdown, positioned_note,
};

fn paragraph(block: &Block) -> &[Inline] {
    let Block::Paragraph(items) = block else {
        panic!("{block:?}")
    };
    items
}

#[test]
fn clipped_reference_and_definition_are_visible_on_desktop_too() {
    // From the clipper's Markdown article, including the punctuation before the call.
    let doc = parse_markdown(
        "definition lists,[^1] and Markdown inside HTML blocks.\n\n[^1]: Technically HTML description lists",
    );
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(
        paragraph(&doc.blocks[0]),
        &[
            Inline::Text("definition lists,".into()),
            Inline::Text("¹".into()),
            Inline::Text(" and Markdown inside HTML blocks.".into())
        ]
    );
    assert_eq!(
        paragraph(&doc.blocks[1]),
        &[
            Inline::Text("1. ".into()),
            Inline::Text("Technically HTML description lists".into())
        ]
    );
}

#[test]
fn numbers_follow_calls_and_keep_formatted_paragraphs() {
    let source = "[^last]: Third\n\nSee[^b] and ^[**two**] again[^b], then[^last].\n\n[^b]: **one**\n\n    [More](https://example.org)\n\nEnd";
    let doc = positioned_note(source);
    assert_eq!(doc.blocks.len(), 6, "{:?}", doc.blocks);
    assert_eq!(paragraph(&doc.blocks[1]), &[Inline::Text("End".into())]);
    assert!(
        matches!(paragraph(&doc.blocks[2]), [Inline::Text(n),Inline::Strong(s)] if n=="1. " && s==&[Inline::Text("one".into())])
    );
    assert!(
        matches!(paragraph(&doc.blocks[3]), [Inline::Link{url,..}] if url=="https://example.org")
    );
    assert!(
        matches!(paragraph(&doc.blocks[4]), [Inline::Text(n),Inline::Strong(s)] if n=="2. " && s==&[Inline::Text("two".into())])
    );
    assert_eq!(
        paragraph(&doc.blocks[5]),
        &[Inline::Text("3. ".into()), Inline::Text("Third".into())]
    );
    let markers = doc
        .positions
        .spans
        .iter()
        .enumerate()
        .filter_map(|(index, range)| {
            let marker = doc.positions.footnotes.get(&index)?;
            Some((marker.number, marker.definition, &source[range.clone()]))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        markers,
        [
            (1, false, "[^b]"),
            (2, false, "^[**two**]"),
            (1, false, "[^b]"),
            (3, false, "[^last]"),
            (1, true, "[^b]:"),
            (2, true, "^["),
            (3, true, "[^last]:")
        ]
    );
}

#[test]
fn literals_do_not_create_calls_or_hide_orphaned_text() {
    let source = "---\ntitle: '[^n] ^[a]'\n---\n\n`[^n] ^[c]` $x[^n]$ $$y^[d]$$ \\^[escaped] [^missing]\n\n```\n[^n] ^[example]\n```\n\n[^n]: **Orphan**";
    let doc = positioned_note(source);
    assert!(doc.positions.footnotes.is_empty());
    let text = paragraph(&doc.blocks[0])
        .iter()
        .map(|inline| match inline {
            Inline::Text(s) | Inline::Code(s) => s.as_str(),
            _ => panic!("{inline:?}"),
        })
        .collect::<String>();
    assert_eq!(text, "[^n] ^[c] $x[^n]$ $$y^[d]$$ ^[escaped] [^missing]");
    assert!(matches!(&doc.blocks[1],Block::Code{content,..} if content=="[^n] ^[example]"));
    assert!(
        matches!(paragraph(&doc.blocks[2]), [Inline::Text(label),Inline::Strong(value)] if label=="[^n]: " && value==&[Inline::Text("Orphan".into())])
    );
}

#[test]
fn a_definition_like_line_in_display_math_is_not_a_note() {
    let source = "$$\n[^x]: y\n$$\n\nOutside[^x]";
    let doc = positioned_note(source);
    assert!(doc.positions.footnotes.is_empty());
    assert_eq!(
        paragraph(&doc.blocks[0]),
        &[Inline::Text("$$\n[^x]: y\n$$".into())]
    );
}
