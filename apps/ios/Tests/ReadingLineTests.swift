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
