import XCTest

final class EmphasisTests: XCTestCase {
  func testToggleAroundSelectionOrCaret() {
    for marker in ["*", "**"] {
      let word = "Formatme🖋"
      let raw = "à " + word as NSString
      let original = raw.range(of: word)
      let wrap = EmphasisEdit(source: raw, selection: original, marker: marker)
      let marked = raw.replacingCharacters(in: wrap.range, with: wrap.text) as NSString
      XCTAssertEqual(marked as String, "à " + marker + word + marker)
      let caret = NSRange(location: wrap.selection.location + 3, length: 0)
      for selected in [wrap.selection, marked.range(of: marker + word + marker), caret] {
        let unwrap = EmphasisEdit(source: marked, selection: selected, marker: marker)
        XCTAssertEqual(
          marked.replacingCharacters(in: unwrap.range, with: unwrap.text), raw as String)
        XCTAssertEqual(
          unwrap.selection,
          selected == caret ? NSRange(location: original.location + 3, length: 0) : original)
      }
    }
  }
}
