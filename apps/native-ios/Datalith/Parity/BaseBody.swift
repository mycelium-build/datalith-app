import SwiftUI

// The registry of BaseBody (architecture §12.7): how each body of a Base view is drawn. The core
// holds the rows, cells, groups and summaries; a tap, a long press and a typed cell go back to it.
// A new body fails this build until it is drawn here.

struct BaseBodyHost: View {
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void

  var body: some View {
    switch base.body {
    case .loading(let text):
      message(text)
    case .error(let title, let message):
      VStack(spacing: 8) {
        Text(title).foregroundStyle(Theme.ink)
        Text(message).themeFont(.code, .footnote).foregroundStyle(Theme.danger)
      }.padding().frame(maxWidth: .infinity)
    case .empty(let text):
      message(text)
    case .table(let grid):
      BaseTable(grid: grid, base: base, dispatch: dispatch)
    case .list(let grid, let separator, let indent):
      BaseLines(grid: grid, separator: separator, indent: indent, base: base, dispatch: dispatch)
    case .cards(let grid):
      BaseCards(grid: grid, base: base, frame: frame, dispatch: dispatch)
    case .kanban(let grid):
      KanbanView(grid: grid, base: base, frame: frame, dispatch: dispatch)
    case .graph(let session):
      frame.graph(session)
    }
  }

  private func message(_ text: String) -> some View {
    Text(text).foregroundStyle(Theme.muted).padding().frame(maxWidth: .infinity)
  }
}

/// A card's cover: a vault image or a web address.
struct Cover: View {
  let path: String
  let frame: DocumentFrame
  @State private var bitmap: UIImage?

  var body: some View {
    Color.clear.aspectRatio(1.5, contentMode: .fit).overlay {
      if let url = URL(string: path), ["https", "http"].contains(url.scheme?.lowercased() ?? "") {
        AsyncImage(url: url) { image in
          image.resizable().scaledToFill()
        } placeholder: {
          Theme.mutedSurface
        }
      } else if let bitmap {
        Image(uiImage: bitmap).resizable().scaledToFill()
      } else {
        Theme.mutedSurface
      }
    }
    .clipped().accessibilityHidden(true)
    .task(id: path) {
      if !path.hasPrefix("https://"), !path.hasPrefix("http://") { bitmap = await frame.cover(path) }
    }
  }
}
