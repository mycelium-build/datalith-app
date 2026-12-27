import SwiftUI

struct WindowNote: Codable, Hashable {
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
      FolderScreen(start: note)
        .textStyle(.ui)
        .tint(Colors.accent)
        .preferredColorScheme(Preferences.shared.scheme)
    }
  }
}
