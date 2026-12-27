import SwiftUI

struct NoteSource {
  let text: String
  let blocks: [NoteBlock]

  init(_ text: String, path: String, catalog: MobileCatalog) {
    self.text = text
    blocks = catalog.reader(current: path, source: text).blocks.filter {
      switch $0.content {
      case .items, .item, .quote: false
      default: true
      }
    }
  }

  func position(_ index: Int, run: Int = 0, offset: Int = 0) -> Int {
    guard blocks.indices.contains(index) else { return 0 }
    let block = blocks[index]
    switch block.content {
    case .heading(_, let spans), .paragraph(let spans):
      guard spans.indices.contains(run) else { return Int(block.sourceStart) }
      let span = spans[run]
      return min(Int(span.sourceStart) + offset, Int(span.sourceEnd))
    default: return Int(block.sourceStart)
    }
  }
}

/// Ask the displayed text for its glyphs so the tap follows actual line breaks and Dynamic Type.
struct SourcePosition: ViewModifier {
  let runs: ArraySlice<Run>
  let edit: (Int, Int) -> Void
  @State private var layout: Text.Layout?

  func body(content: Content) -> some View {
    content
      .onPreferenceChange(Text.LayoutKey.self) { layout = $0.first?.layout }
      .simultaneousGesture(SpatialTapGesture().onEnded { tap in
        if let position = hit(tap.location) { edit(position.run, position.offset) }
      })
  }

  private func hit(_ point: CGPoint) -> (run: Int, offset: Int)? {
    guard let layout, let line = layout.min(by: {
      abs($0.typographicBounds.rect.midY - point.y) < abs($1.typographicBounds.rect.midY - point.y)
    }), let first = layout.first?.first?.characterIndices.first else { return nil }
    let glyphs = line.flatMap { $0 }
    guard let glyph = glyphs.min(by: {
      abs($0.typographicBounds.rect.midX - point.x) < abs($1.typographicBounds.rect.midX - point.x)
    }), let index = glyph.characterIndices.first else { return nil }
    var cursor = first.distance(to: index)
    for (i, run) in zip(runs.indices, runs) {
      let count = run.value.utf16.count
      let extra = run.link?.hasPrefix("http") == true ? 1 : 0
      if cursor < count + extra {
        guard run.link == nil else { return nil }
        let ns = run.value as NSString
        let range = ns.rangeOfComposedCharacterSequence(at: max(0, cursor))
        return (i, point.x > glyph.typographicBounds.rect.midX ? NSMaxRange(range) : range.location)
      }
      cursor -= count + extra
    }
    return nil
  }
}
