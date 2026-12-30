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
  private var asked: CGFloat?

  func resized(_ next: CGFloat) {
    if width != nil { wrapped = true }
    width = next
  }

  /// The reader scrolls, or something else than a wrap places the note.
  func release() {
    wrapped = false
    kept = nil
    asked = nil
  }

  /// Another page takes over, on the other screen of the Duo for instance: find the line that was read.
  func resume(_ place: ReadingPlace) {
    guard case .paragraph(let index, _, let line?) = place else { return }
    paragraph = index
    character = line.character
    top = line.top
    padding = line.padding
    wrapped = true
    kept = place.position
    asked = nil
  }

  func visible(in index: Int) -> ReadingPlace.Line? {
    index == paragraph ? ReadingPlace.Line(character: character, top: top, padding: padding) : nil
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
    if text == nil && character > 0 { return nil }
    // SwiftUI can drop the second of two scrolls in one update. Wait until the lines and the paragraph
    // come from the same wrap, and scroll once.
    if let padding { guard let text, abs(row.height - text.height - padding) < 1 else { return nil } }
    let start = top - (text?.top(of: character) ?? 0)
    let anchor = start / row.travel
    guard anchor != asked else { return nil }
    kept = ReadingPlace.paragraph(paragraph, anchor: anchor).position
    asked = anchor
    return kept
  }

  /// SwiftUI can drop a scroll asked while it lays out a fold of the Duo. Ask again after that layout, with
  /// a position that differs from the last one.
  func missed() -> ScrollPosition? {
    guard let asked, let row, var next = kept, abs(row.top - asked * row.travel) >= 1 else { return nil }
    next.scrollTo(id: row.paragraph, anchor: UnitPoint(x: 0.5, y: asked))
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
  // While the Duo folds, several pages show the note. Only the one being read shares its position: two
  // scroll views that answer each other's moves can freeze the app.
  @State private var own = ScrollPosition(idType: Int.self)

  func body(content: Content) -> some View {
    let reading = navigation.isRead(on: line)
    let shared = navigation.position
    content
      .scrollPosition(Binding(get: { reading ? shared : own }, set: { next in
        if navigation.isRead(on: line) { navigation.scroll(next) } else { own = next }
      }), anchor: .top)
      .onChange(of: shared) { _, next in
        guard navigation.isRead(on: line) else { return }
        own = next
        line.placed(next)
      }
  }
}
