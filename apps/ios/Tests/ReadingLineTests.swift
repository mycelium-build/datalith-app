import Foundation
import SwiftUI
import Testing

@testable import DatalithDuo

private let wide = LineStarts(lines: [(0, 0), (80, 25), (160, 50), (240, 75)], height: 100)
private let narrow = LineStarts(lines: [(0, 0), (50, 25), (100, 50), (150, 75), (200, 100), (250, 125)], height: 150)

private func row(_ top: CGFloat, height: CGFloat, width: CGFloat) -> ReadingLine.Row {
  ReadingLine.Row(paragraph: 3, first: true, top: top, height: height, travel: 500, width: width)
}

// The wrapped line that holds the same character takes the place of the first visible one.
@MainActor @Test func theFirstVisibleLineStaysWhenTheNoteWrapsAndComesBack() {
  let line = ReadingLine()
  line.resized(942)
  line.texts[3] = wide
  line.moved(row(-52, height: 100, width: 942))
  #expect(line.correction() == nil)

  // Nothing moves until the lines of the new wrap are known.
  line.moved(row(-52, height: 150, width: 674))
  line.resized(674)
  #expect(line.correction() == nil)
  line.texts[3] = narrow
  #expect(line.correction() == ReadingPlace.paragraph(3, anchor: -77 / 500).position)

  line.resized(942)
  line.texts[3] = wide
  #expect(line.correction() == nil)
  line.moved(row(-52, height: 100, width: 942))
  #expect(line.correction() == ReadingPlace.paragraph(3, anchor: -52 / 500).position)
}

// SwiftUI drops some of the scrolls asked while it lays out a fold of the Duo.
@MainActor @Test func aDroppedScrollIsAskedAgainAfterTheLayout() {
  let line = ReadingLine()
  line.resized(600)
  line.texts[3] = wide
  line.moved(row(-52, height: 100, width: 600))
  #expect(line.missed() == nil)
  line.resized(384)
  line.texts[3] = narrow
  line.moved(row(-52, height: 150, width: 384))
  let asked = line.correction()
  #expect(asked == ReadingPlace.paragraph(3, anchor: -77 / 500).position)

  let again = line.missed()
  #expect(again != nil && again != asked)
  #expect(again?.viewID(type: Int.self) == 3)
  // The page still knows this scroll is its own, and stops asking once the line is there.
  line.placed(again!)
  line.moved(row(-77, height: 150, width: 384))
  #expect(line.correction() == nil && line.missed() == nil)
  #expect(line.visible(in: 3)?.character == 160)

  // A finger on the page has the last word.
  line.moved(row(-52, height: 150, width: 384))
  line.release()
  #expect(line.missed() == nil)
}

// Unfolding the Duo builds the page again, where the same paragraph has fewer lines.
@MainActor @Test func aPlaceReadOnTheClosedDuoOpensOnTheSameLineUnfolded() throws {
  let closed = ReadingLine()
  closed.resized(382)
  closed.texts[3] = narrow
  closed.moved(row(-102, height: 158, width: 382))
  let place = ReadingPlace.paragraph(3, anchor: -102 / 500, line: closed.visible(in: 3))

  let open = ReadingLine()
  open.resized(599)
  open.resume(try JSONDecoder().decode(ReadingPlace.self, from: JSONEncoder().encode(place)))
  open.placed(place.position)
  open.moved(row(-102, height: 108, width: 599))
  // Nothing moves until its lines are those of the new width.
  #expect(open.correction() == nil)
  open.texts[3] = narrow
  #expect(open.correction() == nil)
  open.texts[3] = wide
  #expect(open.correction() == ReadingPlace.paragraph(3, anchor: -52 / 500).position)

  // Places saved by an earlier version have no line.
  let saved = Data(#"{"paragraph":{"_0":2,"anchor":0.05}}"#.utf8)
  #expect(try JSONDecoder().decode(ReadingPlace.self, from: saved) == .paragraph(2, anchor: 0.05))
}

// While the Duo unfolds, two pages show the note for a moment. The one that stays keeps the place.
@MainActor @Test func thePageThatStaysAfterTheUnfoldingFindsThePlaceAgain() {
  let navigation = ReaderNavigation()
  let stays = ReadingLine(), goes = ReadingLine()
  let line = ReadingPlace.Line(character: 216, top: -22, padding: 0)
  navigation.remember(.paragraph(6, anchor: -0.3, line: line))
  navigation.opened(stays)
  navigation.opened(goes)
  #expect(!navigation.isRead(on: stays))
  navigation.closed(goes)
  #expect(navigation.isRead(on: stays))
  #expect(stays.visible(in: 6) == line)
  #expect(navigation.position == navigation.place.position)
}

// Pulling the page down shows the search, and opens it wherever the finger leaves.
@Test func aPullLastsUntilTheFingerLeaves() {
  var touch = DocumentTouch()
  touch.pulls(true)
  #expect(!touch.tracking)
  touch.scrolls(true)
  touch.scrolls(false)
  #expect(touch.tracking)
  touch.pulls(false)
  #expect(!touch.tracking)

  // A sideways drag scrolls nothing and is not followed: the page alone says when it stops.
  touch.scrolls(true)
  touch.scrolls(false)
  #expect(!touch.tracking)
}
