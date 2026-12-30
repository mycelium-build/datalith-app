import Foundation
import Testing

@testable import DatalithDuo

private let text = """
  Start[^b], then ^[an **inline** note].

  [^b]: Written early.

      Second paragraph.

  | Cell |
  | --- |
  | Again[^b] |

  End.
  """

private func note(_ text: String) throws -> NoteSource {
  NoteSource(text, path: "Note.md", catalog: try documentationCatalog(), editable: true)
}

private func offset(_ part: String) -> Int { text.range(of: part)!.lowerBound.utf16Offset(in: text) }

@Test func aFootnoteLeadsToItsTextAndBackToItsFirstCall() throws {
  let note = try note(text)
  let rows = note.paragraphs.map { $0.spans.visibleText }
  #expect(rows == ["Start¹, then ².", "CellAgain¹", "End.", "1. Written early.", "Second paragraph.", "2. an inline note"])
  #expect(note.footnotes == [1: FootnoteRows(definition: 3, call: 0), 2: FootnoteRows(definition: 5, call: 0)])
  #expect(note.firstFootnote == 3)
}

// After an edit, the reader goes back to the paragraph that holds the cursor.
@Test func aPlaceInTheFileFindsItsParagraphWhenFootnotesMoved() throws {
  let note = try note(text)
  #expect(note.paragraph(at: offset("Start")) == 0)
  #expect(note.paragraph(at: offset("inline")) == 5)
  #expect(note.paragraph(at: offset(".\n\n[^b]:")) == 0)
  #expect(note.paragraph(at: offset("\n\n[^b]:")) == 0)
  #expect(note.paragraph(at: offset("early")) == 3)
  #expect(note.paragraph(at: offset("Second")) == 4)
  #expect(note.paragraph(at: offset("Again")) == 1)
  #expect(note.paragraph(at: offset("End")) == 2)
  #expect(note.paragraph(at: text.utf16.count) == 2)
}
