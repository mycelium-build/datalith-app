import SwiftUI

/// A Base's graph view: the core's session drawn on a canvas, its legend under it.
struct BaseGraphView: View {
  let scene: GraphScene
  let dispatch: (Action) -> Void
  let report: (ViewPosition) -> Void

  var body: some View {
    VStack(spacing: 0) {
      GraphInput(scene: scene, dispatch: dispatch, report: report)
      if !scene.model.legend.isEmpty {
        TodoWrap(spacing: 4) {
          ForEach(scene.model.legend.indices, id: \.self) { i in
            let entry = scene.model.legend[i]
            HStack(spacing: 4) {
              Circle().fill(Color(uiColor: entry.color?.uiColor ?? Theme.primary))
                .frame(width: 8, height: 8)
              Text(entry.name).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
            }.padding(.horizontal, 6).padding(.vertical, 3)
              .background(Theme.canvas, in: Capsule())
              .overlay { Capsule().strokeBorder(Theme.border) }
          }
        }.padding(8).fixedSize(horizontal: false, vertical: true).allowsHitTesting(false)
      }
      if !scene.model.summaries.isEmpty {
        Text(scene.model.summaries.joined(separator: "\n")).themeFont(.interface, .caption1)
          .foregroundStyle(Theme.muted).frame(maxWidth: .infinity, alignment: .trailing)
          .padding(8)
      }
    }.clipped()
  }
}

/// The graph of session `session`: the core hands it over before the update that names it.
struct GraphHost: View {
  let session: UInt64
  let dispatch: (Action) -> Void
  let report: (ViewPosition) -> Void
  @State private var scene: GraphScene?

  var body: some View {
    ZStack {
      Color.clear
      if let scene { BaseGraphView(scene: scene, dispatch: dispatch, report: report) }
    }
    .task(id: session) {
      if let graph = Core.shared.app.graph(), graph.id() == session {
        scene = GraphScene(session: graph)
      }
    }
  }
}

/// The graph's Find: a field the core filters by, then the nodes that match.
struct GraphFind: View {
  let title: String
  let query: String
  let rows: [GraphFindRow]
  let empty: String?
  let dispatch: (Action) -> Void
  @State private var typed: String?
  @FocusState private var focused: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
        .accessibilityAddTraits(.isHeader).padding(.horizontal, 20).padding(.top, 28)
      TextField(title, text: Binding(get: { typed ?? query }, set: {
        typed = $0
        dispatch(.graphFindQueryChanged(query: $0))
      }))
      .textFieldStyle(.roundedBorder).autocorrectionDisabled()
      .textInputAutocapitalization(.never).focused($focused)
      .accessibilityIdentifier("graph.query").padding(20)
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(rows, id: \.path) { row in
            Button {
              dispatch(.graphFindChosen(path: row.path))
            } label: {
              VStack(alignment: .leading, spacing: 2) {
                Text(row.label).foregroundStyle(Theme.ink)
                Text(row.path).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
              }
              .padding(.horizontal, 20).frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
              .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("graph.result." + row.path)
          }
          if let empty {
            Text(empty).foregroundStyle(Theme.muted).padding(20)
          }
        }
      }
    }
    .onAppear { focused = true }
  }
}
