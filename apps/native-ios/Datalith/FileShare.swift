import SwiftUI

/// The activity controller can read the file until its sheet has finished dismissing.
final class SharedFile: Identifiable {
  let url: URL
  let text: String?
  private let temporaryDirectory: URL?

  init(url: URL, text: String?, temporaryDirectory: URL? = nil) {
    self.url = url
    self.text = text
    self.temporaryDirectory = temporaryDirectory
  }
  deinit { if let temporaryDirectory { try? FileManager.default.removeItem(at: temporaryDirectory) } }
}

struct ShareFileAction: View {
  let model: AppModel
  let path: String
  var toolbar = false
  @Environment(\.presentsInPane) private var inPane
  @State private var file: SharedFile?

  var body: some View {
    Group {
      if toolbar {
        IconAction(icon: "share", label: "Share", id: "document.share", action: share)
      } else {
        Button("Share…", action: share)
      }
    }
    .sheet(item: $file) { ActivitySheet(file: $0) }
  }

  private func share() {
    Task {
      guard let session = model.service, await model.flush() else { return }
      do {
        let shared = try await session.shareFile(path)
        if inPane {
          model.browserSheet = nil
          model.paneSharedFile = shared
        } else {
          file = shared
        }
      }
      catch { model.showToast(fileMessage(error)) }
    }
  }
}

struct ActivitySheet: UIViewControllerRepresentable {
  let file: SharedFile
  var completed: (() -> Void)?
  func makeUIViewController(context: Context) -> UIActivityViewController {
    var items: [Any] = [file.url]
    if let text = file.text { items.append(text) }
    let controller = UIActivityViewController(activityItems: items, applicationActivities: nil)
    controller.completionWithItemsHandler = { _, _, _, _ in completed?() }
    return controller
  }
  func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
