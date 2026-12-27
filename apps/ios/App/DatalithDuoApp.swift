import SwiftUI

@main
struct DatalithDuoApp: App {
  var body: some Scene {
    WindowGroup {
      FolderScreen()
        .textStyle(.ui)
        .tint(Colors.accent)
    }
  }
}
