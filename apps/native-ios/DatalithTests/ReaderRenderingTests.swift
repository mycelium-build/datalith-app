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
}
