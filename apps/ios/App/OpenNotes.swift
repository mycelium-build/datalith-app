import SwiftUI

struct OpenNotes: View {
  let tabs: NoteTabs
  let select: (Int) -> Void
  let close: (Int) -> Void
  let add: () -> Void

  var body: some View {
    let column = GridItem(.flexible(), spacing: Tokens.fib13)
    ScrollView {
      LazyVGrid(columns: [column, column], spacing: Tokens.fib13) {
        ForEach(tabs.tabs.enumerated(), id: \.element.id) { index, tab in
          card(tab.document, index: index)
        }
      }
      .padding(.horizontal, Tokens.fib13)
      .padding(.top, Tokens.fib34)
      .padding(.bottom, Tokens.barIos + Tokens.fib34)
    }
    .overlay(alignment: .bottomTrailing) {
      Button(action: add) {
        PixelIcon(.plus)
          .frame(width: Tokens.fib34, height: Tokens.fib34)
      }
      .buttonBorderShape(.circle)
      .buttonStyle(.glassProminent)
      .tint(Colors.accent)
      .accessibilityLabel("New Tab")
      .padding(Tokens.fib13)
    }
    .presentationBackground(Colors.surfaceSidebar)
    .presentationDragIndicator(.visible)
  }

  private func card(_ document: OpenDocument?, index: Int) -> some View {
    let active = index == tabs.selected
    let title = document?.entry.title ?? "Empty Tab"
    return Rectangle()
      .fill(Colors.surface)
      .aspectRatio(1, contentMode: .fit)
      .overlay {
        Button { select(index) } label: {
          VStack(alignment: .leading, spacing: Tokens.fib8) {
            HStack(spacing: Tokens.fib8) {
              PixelIcon(document.map { Icon(rawValue: $0.entry.icon) ?? .file } ?? .plus)
              Text(title).textStyle(.uiStrong).lineLimit(1)
            }
            .foregroundStyle(Colors.text)
            .padding(.trailing, Tokens.iconLg)
            if let document { preview(document.content) }
          }
          .padding(Tokens.fib13)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(active ? .isSelected : [])
      }
      .overlay(alignment: .topTrailing) {
        Button { close(index) } label: {
          PixelIcon(.close, size: Tokens.iconSm)
            .foregroundStyle(Colors.textMuted)
            .frame(width: Tokens.rowIos, height: Tokens.rowIos)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Close \(title)")
      }
      .overlay {
        Rectangle().strokeBorder(
          active ? Colors.accent : Colors.border, lineWidth: active ? Tokens.focusWidth : Tokens.borderWidth)
          .allowsHitTesting(false)
      }
  }

  @ViewBuilder private func preview(_ content: OpenDocument.Content) -> some View {
    switch content {
    case .image(let image):
      Image(uiImage: image).resizable().scaledToFit()
    case .text(let source):
      excerpt(source)
    case .note(let reading):
      let lines = reading.paragraphs.prefix(8).map { $0.prefix + $0.runs.map(\.value).joined() }
      excerpt(lines.joined(separator: "\n"))
    }
  }

  private func excerpt(_ text: String) -> some View {
    Text(text)
      .textStyle(.caption)
      .multilineTextAlignment(.leading)
      .foregroundStyle(Colors.textMuted)
  }
}

struct EmptyTab: View {
  private static let rows: [Substring] = {
    guard let url = Bundle.main.url(forResource: "datalith", withExtension: "txt"),
      let logo = try? String(contentsOf: url, encoding: .utf8)
    else { return [] }
    return logo.split(separator: "\n")
  }()

  var body: some View {
    Canvas { context, size in
      let shades: [Character: Double] = ["M": 0.65, "1": 0.25, "2": 0.4, "I": 1, "0": 0.45]
      let pixel = size.width / CGFloat(Self.rows.count)
      for (y, row) in Self.rows.enumerated() {
        for (x, cell) in row.enumerated() {
          guard let shade = shades[cell] else { continue }
          let rect = CGRect(x: CGFloat(x) * pixel, y: CGFloat(y) * pixel, width: pixel, height: pixel)
          context.fill(Path(rect), with: .color(Colors.text.opacity(shade)))
        }
      }
    }
    .frame(width: 224, height: 224)
    .opacity(0.24)
    .accessibilityLabel("Empty Tab")
  }
}
