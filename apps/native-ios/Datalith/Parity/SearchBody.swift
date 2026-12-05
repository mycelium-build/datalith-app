import SwiftUI

// The registry of SearchBody (architecture §12.7): how the search panel shows what the core says
// it holds. The field's text stays here and goes to the core as typed; hints, rows, scores and
// their tiers are the core's. A hardware keyboard's ↑ ↓ pick a row and Return opens it.

/// What the core says the panel holds, under the field.
struct SearchBodyView: View {
  let content: SearchBody
  let selection: String?
  let open: (String) -> Void
  @Environment(\.dynamicTypeSize) private var size

  var body: some View {
    switch content {
    case .hint(let text), .searching(let text):
      Text(text).foregroundStyle(Theme.muted).padding()
    case .indexing(let text):
      HStack(spacing: 12) {
        ProgressView()
        Text(text).foregroundStyle(Theme.muted)
      }.padding().accessibilityElement(children: .combine)
    case .recents(let title, let rows):
      Text(title).themeFont(.headings, .headline).padding(.horizontal, 16).padding(.vertical, 8)
        .accessibilityAddTraits(.isHeader)
      ForEach(rows, id: \.path) { row in
        self.row(path: row.path, name: row.name, folder: row.folder, icon: row.icon, hit: nil)
      }
    case .results(let hits):
      ForEach(hits, id: \.path) { hit in
        self.row(path: hit.path, name: hit.name, folder: hit.folder, icon: hit.icon, hit: hit)
      }
    }
  }

  private func row(path: String, name: String, folder: String?, icon: IconId, hit: SearchHit?) -> some View {
    Button { open(path) } label: {
      HStack(alignment: .top, spacing: 8) {
        Pixel(icon.assetName).foregroundStyle(Theme.ink)
        VStack(alignment: .leading, spacing: 4) {
          let layout = size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6))
          layout {
            Text(name).fontWeight(.semibold)
            if let folder { Text(folder).themeFont(.interface, .caption1).lineLimit(1).foregroundStyle(Theme.muted) }
            if let hit {
              if !size.isAccessibilitySize { Spacer(minLength: 0) }
              badge(hit)
            }
          }
          if let hit, !hit.excerpt.isEmpty {
            Text(excerpt(hit)).themeFont(.interface, .subheadline).foregroundStyle(Theme.muted)
              .lineLimit(1).truncationMode(.tail)
          }
        }
      }.multilineTextAlignment(.leading).padding(.horizontal, 16).padding(.vertical, 6)
        .frame(maxWidth: .infinity, minHeight: hit == nil ? 44 : 56, alignment: .leading)
        .background(selection == path ? Theme.mutedSurface : .clear).contentShape(Rectangle())
    }.buttonStyle(.plain).pointerHighlight()
      .accessibilityAddTraits(selection == path ? .isSelected : [])
      .accessibilityIdentifier((hit == nil ? "recent." : "result.") + path).id(path)
  }

  private func tint(_ tier: ScoreTier) -> Color {
    switch tier {
    case .high: Color(uiColor: Theme.success)
    case .medium: Color(uiColor: Theme.warning)
    case .low: Color(uiColor: Theme.info)
    }
  }

  private func badge(_ hit: SearchHit) -> some View {
    let color = tint(hit.tier)
    return Text(verbatim: hit.score)
      .themeFont(.interface, .caption1).monospacedDigit().foregroundStyle(color).fixedSize()
      .padding(.horizontal, 5).padding(.vertical, 2)
      .background(color.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
  }

  private func excerpt(_ hit: SearchHit) -> AttributedString {
    var result = AttributedString(hit.excerpt)
    let units = Array(hit.excerpt.utf16)
    for highlight in hit.highlights {
      let start = Int(min(highlight.start, UInt32(units.count)))
      let end = Int(min(max(highlight.end, highlight.start), UInt32(units.count)))
      let ns = NSRange(location: start, length: end - start)
      if let range = Range(ns, in: hit.excerpt), let indices = Range(range, in: result) {
        result[indices].backgroundColor = Color(uiColor: Theme.warning).opacity(0.3)
        result[indices].inlinePresentationIntent = .stronglyEmphasized
      }
    }
    return result
  }
}
