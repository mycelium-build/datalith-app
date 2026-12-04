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
