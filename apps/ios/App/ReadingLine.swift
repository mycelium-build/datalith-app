import SwiftUI

/// Where each line of a paragraph starts: its first character and its height in the text.
struct LineStarts {
  let lines: [(character: Int, top: CGFloat)]
  let height: CGFloat

  func line(at y: CGFloat) -> (character: Int, top: CGFloat)? {
    lines.last { $0.top <= y } ?? lines.first
  }

  func top(of character: Int) -> CGFloat {
    lines.last { $0.character <= character }?.top ?? 0
  }
}

extension LineStarts {
  init(_ layout: Text.Layout) {
    height = layout.last?.typographicBounds.rect.maxY ?? 0
    guard let start = layout.first?.first?.characterIndices.first else { lines = []; return }
    lines = layout.compactMap { line in
      line.first?.characterIndices.first.map { (start.distance(to: $0), line.typographicBounds.rect.minY) }
    }
  }
}

/// Keeps the first visible line in place when a new width wraps the note. The line is remembered by its
/// first character until the reader scrolls, so a panel that opens then closes gives back the same view.
@MainActor final class ReadingLine {
  struct Row: Equatable, Sendable {
    let paragraph: Int
    let first: Bool
    let top: CGFloat
    let height: CGFloat
    let travel: CGFloat
    let width: CGFloat
  }

  var texts: [Int: LineStarts] = [:]
  nonisolated(unsafe) private(set) var paragraph: Int?
  private var character = 0
  private var top: CGFloat = 0
  private var padding: CGFloat?
  private var width: CGFloat?
  private var row: Row?
  private var wrapped = false
  private var kept: ScrollPosition?

  func resized(_ next: CGFloat) {
    if width != nil { wrapped = true }
    width = next
  }

  /// The reader scrolls, or something else than a wrap places the note.
  func release() {
    wrapped = false
    kept = nil
  }

  func placed(_ position: ScrollPosition) {
    if !position.isPositionedByUser && position != kept { release() }
  }

  func moved(_ next: Row) {
    // The first row at another width belongs to a wrap that has not been announced yet.
    if next.first, !wrapped, next.width == width {
      let line = texts[next.paragraph]?.line(at: -next.top)
      paragraph = next.paragraph
      character = line?.character ?? 0
      top = next.top + (line?.top ?? 0)
      padding = texts[next.paragraph].map { next.height - $0.height }
    }
    if next.paragraph == paragraph { row = next }
  }

  /// Where to scroll after a wrap, or nil when the line is already there.
  func correction() -> ScrollPosition? {
    guard wrapped, let paragraph, let row, row.width == width, row.travel > 0 else { return nil }
    let text = texts[paragraph]
    // SwiftUI can drop the second of two scrolls in one update. Wait until the lines and the paragraph
    // come from the same wrap, and scroll once.
    if let padding { guard let text, abs(row.height - text.height - padding) < 1 else { return nil } }
    let start = top - (text?.top(of: character) ?? 0)
    let next = ReadingPlace.paragraph(paragraph, anchor: start / row.travel).position
    guard next != kept else { return nil }
    kept = next
    return next
  }
}

/// Tells the note where the first visible paragraph is, and where its lines start.
struct LineTracking: ViewModifier {
  let line: ReadingLine
  let paragraph: ReadingRow
  let index: Int
  let viewport: Namespace.ID
  let top: CGFloat
  let height: CGFloat
  let changed: (ReadingLine.Row?) -> Void

  func body(content: Content) -> some View {
    content
      .onPreferenceChange(Text.LayoutKey.self) { texts in
        // Images change height with the note. Their paragraph keeps its own top.
        let images = paragraph.runs.contains { $0.media != nil }
        line.texts[index] = images ? nil : texts.last.map { LineStarts($0.layout) }
        if line.paragraph == index { changed(nil) }
      }
      .onDisappear { line.texts[index] = nil }
      .onGeometryChange(for: ReadingLine.Row?.self) { proxy in
        let frame = proxy.frame(in: .named(viewport))
        let first = frame.minY <= top && frame.maxY + Tokens.fib13 > top
        guard first || line.paragraph == index else { return nil }
        return ReadingLine.Row(paragraph: index, first: first, top: frame.minY - top,
          height: frame.height, travel: height - frame.height, width: proxy.bounds(of: .named(viewport))?.width ?? 0)
      } action: { row in
        if let row { changed(row) }
      }
  }
}

/// Only this reads where the page is. Moving it must not redraw the paragraphs.
struct NotePosition: ViewModifier {
  let navigation: ReaderNavigation
  let line: ReadingLine

  func body(content: Content) -> some View {
    content
      .scrollPosition(Binding(get: { navigation.position }, set: navigation.scroll), anchor: .top)
      .onChange(of: navigation.position) { _, next in line.placed(next) }
  }
}
