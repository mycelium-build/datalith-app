import SwiftUI

/// Ask the displayed text for its glyphs so the tap follows actual line breaks and Dynamic Type.
struct SourcePosition: ViewModifier {
  let runs: ArraySlice<NoteSpan>
  let edit: ((Int, Int) -> Void)?
  let follow: ((Footnote) -> Void)?
  @State private var layout: Text.Layout?

  func body(content: Content) -> some View {
    content
      .onPreferenceChange(Text.LayoutKey.self) { layout = $0.first?.layout }
      .simultaneousGesture(SpatialTapGesture().onEnded { tap in
        if let note = footnote(at: tap.location) { follow?(note) }
        else if let edit, let position = hit(tap.location) { edit(position.run, position.offset) }
      })
      .overlay(alignment: .topLeading) {
        // An overlay centres several views on each other: every zone starts from the same corner.
        ZStack(alignment: .topLeading) {
          let links = self.links
          ForEach(links.indices, id: \.self) { i in
            let region = links[i]
            Color.clear
              .frame(width: region.rect.width, height: region.rect.height)
              .modifier(region.action)
              .offset(x: region.rect.minX, y: region.rect.minY)
          }
          let notes = regions { $0.footnote != nil }
          ForEach(notes.indices, id: \.self) { i in
            let (note, rect) = notes[i]
            Color.clear
              .frame(width: rect.width, height: rect.height)
              .accessibilityElement()
              .accessibilityLabel(note.footnote?.label ?? "")
              .accessibilityAddTraits(.isLink)
              .accessibilityAction { if let footnote = note.footnote { follow?(footnote) } }
              .allowsHitTesting(false)
              .offset(x: rect.minX, y: rect.minY)
          }
        }
      }
  }

  // A raised number is thinner than a finger: the nearest one wins, unless the finger is on a link.
  private func footnote(at point: CGPoint) -> Footnote? {
    let near = regions { $0.footnote != nil }
      .filter { $0.rect.insetBy(dx: -Tokens.fib13, dy: -Tokens.fib3).contains(point) }
    guard !near.isEmpty, !links.contains(where: { $0.rect.contains(point) }) else { return nil }
    return near.min { abs($0.rect.midX - point.x) < abs($1.rect.midX - point.x) }?.run.footnote
  }

  private var links: [(rect: CGRect, action: ReadingLink)] {
    regions { $0.link != nil }.compactMap { run, rect in
      guard let link = run.link else { return nil }
      return (rect, ReadingLink(destination: link, url: link.url(target: run.target), label: run.value))
    }
  }

  private func regions(of chosen: (NoteSpan) -> Bool) -> [(run: NoteSpan, rect: CGRect)] {
    guard runs.contains(where: chosen), let layout,
      let first = layout.first?.first?.characterIndices.first else { return [] }
    var result: [(NoteSpan, CGRect)] = []
    var start = 0
    for run in runs {
      let end = start + run.value.utf16.count + (run.showsLinkArrow ? 1 : 0)
      defer { start = end }
      guard chosen(run) else { continue }
      for line in layout {
        var box = CGRect.null
        for glyph in line.flatMap({ $0 }) {
          if let index = glyph.characterIndices.first, (start..<end).contains(first.distance(to: index)) {
            box = box.union(glyph.typographicBounds.rect)
          }
        }
        if !box.isNull { result.append((run, box)) }
      }
    }
    return result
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
      let extra = run.showsLinkArrow ? 1 : 0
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

private extension Footnote {
  var label: String { definition ? "Back to reference \(number)" : "Note \(number)" }
}

// One action for all the links of a note, like FileCommands.
@MainActor final class NoteLinks {
  private var open: (URL) -> OpenURLAction.Result = { _ in .discarded }
  private lazy var action = OpenURLAction { [unowned self] in open($0) }

  func update(_ open: @escaping (URL) -> OpenURLAction.Result) -> OpenURLAction {
    self.open = open
    return action
  }
}

struct ReadingLink: ViewModifier {
  let destination: Destination
  let url: URL?
  let label: String
  @Environment(\.openURL) private var openURL
  @Environment(\.fileCommands) private var commands

  func body(content: Content) -> some View {
    Button {
      if let url { openURL(url) }
      else if case .missing(let target) = destination {
        commands?.perform(.notice("“\(target.removingPercentEncoding ?? target)” doesn’t exist."))
      } else { commands?.perform(.notice("This link is unavailable.")) }
    } label: { content.contentShape(Rectangle()) }
      .buttonStyle(TouchStyle())
      .accessibilityLabel(label)
      .accessibilityAddTraits(.isLink)
      .contextMenu {
        if let url {
          Button("Open") { openURL(url) }
          if url.scheme == "datalith-reader" {
            Button("Open in a New Tab") { commands?.perform(.openInTab(url)) }
          }
          Button("Copy Link") { commands?.perform(.copyDestination(url)) }
        }
      }
  }
}
