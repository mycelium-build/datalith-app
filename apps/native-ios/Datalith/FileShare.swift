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
  @State private var file: SharedFile?

  var body: some View {
    Group {
      if toolbar {
        IconAction(icon: "share", label: "Share", id: "image.share", action: share)
      } else {
        Button("Share…", action: share)
      }
    }
    .sheet(item: $file) { ActivitySheet(file: $0) }
  }

  private func share() {
    Task {
      guard let session = model.service, await model.flush() else { return }
      do { file = try await session.shareFile(path) }
      catch { model.showToast(fileMessage(error)) }
    }
  }
}

private struct ActivitySheet: UIViewControllerRepresentable {
  let file: SharedFile
  func makeUIViewController(context: Context) -> UIActivityViewController {
    var items: [Any] = [file.url]
    if let text = file.text { items.append(text) }
    let controller = UIActivityViewController(activityItems: items, applicationActivities: nil)
    controller.view.accessibilityIdentifier = "file.activities"
    return controller
  }
  func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
