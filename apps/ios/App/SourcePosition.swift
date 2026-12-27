import SwiftUI

/// Ask the displayed text for its glyphs so the tap follows actual line breaks and Dynamic Type.
struct SourcePosition: ViewModifier {
  let runs: ArraySlice<NoteSpan>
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
      let extra = run.target?.hasPrefix("http") == true ? 1 : 0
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
