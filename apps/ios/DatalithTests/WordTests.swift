import SwiftUI
import XCTest

@testable import Datalith

final class WordTests: XCTestCase {
  @MainActor func testPassageMarksOnlyMatchedWordsUntilCloseOrEdit() async throws {
    let file = try XCTUnwrap(fileTree(files: ["Atlas.md"], folders: []).first)
    let hit = RankedHit(
      item: file, score: 1, snippet: "🗺 Paris, été",
      highlights: [MatchRange(start: 3, end: 8), MatchRange(start: 10, end: 13)])
    let passage = Passage(hit: hit, query: "par ete")
    let vault = Vault()
    vault.source = "Start\n\nParis and **été**."
    vault.passage = passage
    XCTAssertEqual(passage.target([(0, "Start"), (7, "Paris and **été**.")]), 7)
    try await Task.sleep(for: .milliseconds(2100))
    let color = palette(dark: false).searchHighlight
    let original = try AttributedString(markdown: "🗺 Paris and **été**. PARIS")
    let marked = try XCTUnwrap(vault.passage?.highlighted(original, color: color))
    let words = marked.runs.filter { $0.backgroundColor == color }.map {
      String(marked[$0.range].characters)
    }
    XCTAssertEqual(words, ["Paris", "été", "PARIS"])
    let summer = try XCTUnwrap(marked.range(of: "été"))
    XCTAssertTrue(marked[summer].inlinePresentationIntent?.contains(.stronglyEmphasized) == true)
    vault.closeSearch()
    XCTAssertNil(vault.passage)
    vault.passage = passage
    vault.source += "!"
    XCTAssertNil(vault.passage)
  }
}

extension WordTests {
  func testSearchUsesThemeHighlightIncludingAlpha() {
    for dark in [false, true] {
      let colors = palette(dark: dark)
      XCTAssertEqual(colors.searchHighlight, Color(rgba: colors.highlight))
    }
  }
}
