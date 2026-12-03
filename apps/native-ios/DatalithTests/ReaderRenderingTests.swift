import UIKit
import XCTest

@testable import Datalith

/// S2 review, bug 6: struck text is drawn struck through and a #tag in the accent, as the old
/// Android reader drew them. XCUITest cannot read text attributes, so this builds the reader's text
/// in the app, from the spans the core gives.
@MainActor
final class ReaderRenderingTests: XCTestCase {
  private func span(_ text: String, _ role: SpanRole, struck: Bool = false, at start: UInt32)
    -> ReaderSpan
  {
    ReaderSpan(
      text: text, role: role, bold: false, italic: false, code: false, strikethrough: struck,
      sourceStart: start, sourceEnd: start + UInt32(text.utf16.count), row: 0, column: 0,
      file: nil)
  }

  func testStruckTextAndTagsKeepTheirLook() throws {
    // `~~Friday~~ Monday #planning`
    let spans = [
      span("Friday", .text, struck: true, at: 2), span(" Monday ", .text, at: 10),
      span("#planning", .tag, at: 18),
    ]
    let block = ReaderBlock(
      id: 0, kind: .paragraph, level: 0, quoteDepth: 0, number: nil, task: nil, spans: spans,
      sourceStart: 0, sourceEnd: 27)
    let reader = ReaderView(
      properties: [], propertiesError: nil, propertiesSource: nil, blocks: [block],
      placeholder: nil, tasksEnabled: true, editAction: nil, imageAction: "")
    let view = DocumentView(
      visit: 1, path: "Plan.md", title: "Plan", caption: nil, readOnly: nil,
      body: .noteReading(reader: reader), restore: nil)
    let text = ReaderText(
      view: view, reader: reader, images: [:], width: 320, traits: UITraitCollection.current,
      taps: ReaderTaps(reader: reader, dispatch: { _ in })
    ).build()
    let string = text.string as NSString
    func attribute(_ key: NSAttributedString.Key, of word: String) -> Any? {
      text.attribute(key, at: string.range(of: word).location, effectiveRange: nil)
    }
    // Theme colours are dynamic: compared as drawn.
    func color(of word: String) -> UIColor? {
      (attribute(.foregroundColor, of: word) as? UIColor)?.resolvedColor(with: .current)
    }
    let link = Theme.link.resolvedColor(with: .current)
    XCTAssertEqual(
      attribute(.strikethroughStyle, of: "Friday") as? Int, NSUnderlineStyle.single.rawValue)
    XCTAssertNil(attribute(.strikethroughStyle, of: "Monday"))
    XCTAssertEqual(color(of: "#planning"), link)
    XCTAssertNotEqual(color(of: "Monday"), link)
    // A tag is no link: a tap on it does nothing.
    XCTAssertNil(attribute(.link, of: "#planning"))
  }

  /// S2I review, blocker: a table whose header has a blank cell (`| | Planned | Actual |`) gives
  /// an empty span; building the reader's text keeps the cell and does not read a font at its
  /// first character (it threw NSRangeException).
  func testATableWithABlankHeaderCellBuilds() throws {
    func cell(_ text: String, row: UInt32, column: UInt32, at start: UInt32) -> ReaderSpan {
      ReaderSpan(
        text: text, role: .text, bold: false, italic: false, code: false, strikethrough: false,
        sourceStart: start, sourceEnd: start + UInt32(text.utf16.count), row: row, column: column,
        file: nil)
    }
    let spans = [
      cell("", row: 0, column: 0, at: 2), cell("Planned", row: 0, column: 1, at: 4),
      cell("Actual", row: 0, column: 2, at: 14), cell("Mon", row: 1, column: 0, at: 49),
      cell("3", row: 1, column: 1, at: 55), cell("4", row: 1, column: 2, at: 59),
    ]
    let block = ReaderBlock(
      id: 0, kind: .table, level: 0, quoteDepth: 0, number: nil, task: nil, spans: spans,
      sourceStart: 0, sourceEnd: 62)
    let reader = ReaderView(
      properties: [], propertiesError: nil, propertiesSource: nil, blocks: [block],
      placeholder: nil, tasksEnabled: true, editAction: nil, imageAction: "")
    let view = DocumentView(
      visit: 1, path: "Week.md", title: "Week", caption: nil, readOnly: nil,
      body: .noteReading(reader: reader), restore: nil)
    let text = ReaderText(
      view: view, reader: reader, images: [:], width: 320, traits: UITraitCollection.current,
      taps: ReaderTaps(reader: reader, dispatch: { _ in })
    ).build()
    var table: ReaderTable?
    text.enumerateAttribute(.attachment, in: NSRange(location: 0, length: text.length)) { value, _, _ in
      if let value = value as? ReaderTable { table = value }
    }
    let cells = try XCTUnwrap(table).cells
    XCTAssertEqual(cells.map { $0.map(\.string) }, [["", "Planned", "Actual"], ["Mon", "3", "4"]])
  }
}
