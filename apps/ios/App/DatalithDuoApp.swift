import SwiftUI

struct WindowNote: Codable, Hashable {
  var id = UUID()
  let folder: Data
  let path: String
}

@main
struct DatalithDuoApp: App {
  init() {
    start(dataDir: URL.applicationSupportDirectory.path)
  }

  var body: some Scene {
    WindowGroup(for: WindowNote.self) { $note in
      GeometryReader { proxy in
        let layout = PanelLayout(proxy: proxy)
        FolderScreen(start: note)
          .environment(\.closeAtEnd, !layout.phone && !layout.tablet)
      }
      .scrollEdgeEffectStyle(.soft, for: .vertical)
      .textStyle(.ui)
      .tint(Colors.accent)
      .preferredColorScheme(Preferences.shared.scheme)
    }
  }
}
