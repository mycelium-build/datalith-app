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

  /// The core's share payload (capability `ShareOut`) as a temporary copy the sheet can read.
  nonisolated static func copy(of payload: SharePayload?) throws -> SharedFile? {
    guard let payload else { return nil }
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    let export = directory.appendingPathComponent(payload.name)
    try payload.bytes.write(to: export, options: .atomic)
    return SharedFile(url: export, text: payload.text, temporaryDirectory: directory)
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
