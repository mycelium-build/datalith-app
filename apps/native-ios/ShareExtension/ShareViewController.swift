import SwiftUI
import UniformTypeIdentifiers

final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    guard let context = extensionContext else { return }
    let host = UIHostingController(rootView: ClipSheet(context: context))
    addChild(host)
    host.view.frame = view.bounds
    host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(host.view)
    host.didMove(toParent: self)
    preferredContentSize = CGSize(width: 440, height: 320)
  }
}

struct SharedContent {
  var title = ""
  var url: URL?
  var text = ""
  var author = ""
  var description = ""
  var image = ""

  static func read(_ items: [NSExtensionItem]) async throws -> Self {
    var content = Self()
    var suggestedName: String?
    for item in items {
      if content.title.isEmpty { content.title = item.attributedTitle?.string ?? "" }
      if content.text.isEmpty { content.text = item.attributedContentText?.string ?? "" }
      for provider in item.attachments ?? [] {
        if let plist = try? await provider.value(for: .propertyList) as? [String: Any],
          let page = plist[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: String] {
          content.title = page["title"] ?? content.title
          content.url = page["url"].flatMap(URL.init(string:)) ?? content.url
          if let selection = page["selection"], !selection.isEmpty { content.text = selection }
          content.author = page["author"] ?? ""
          content.description = page["description"] ?? ""
          content.image = page["image"] ?? ""
        }
        if content.url == nil, let value = try? await provider.value(for: .url) {
          let link: URL?
          switch value {
          case let url as URL: link = url
          case let data as Data: link = URL(dataRepresentation: data, relativeTo: nil)
          case let string as String: link = URL(string: string)
          default: link = nil
          }
          if let link, !link.isFileURL { content.url = link }
        }
        if content.text.isEmpty, let value = try? await provider.value(for: .text) {
          switch value {
          case let text as String: content.text = text
          case let attributed as NSAttributedString: content.text = attributed.string
          case let data as Data: content.text = String(data: data, encoding: .utf8) ?? ""
          default: break
          }
        }
        if suggestedName == nil, provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
          suggestedName = provider.suggestedName
        }
      }
    }
    let trimmed = content.text.trimmingCharacters(in: .whitespacesAndNewlines)
    if content.url == nil, let link = URL(string: trimmed), link.host != nil,
      ["https", "http"].contains(link.scheme?.lowercased() ?? "") {
      content.url = link
    }
    guard !trimmed.isEmpty || content.url != nil else { throw CocoaError(.fileReadUnknown) }
    if content.title.isEmpty {
      let line = trimmed == content.url?.absoluteString ? nil : trimmed.split(whereSeparator: \.isNewline).first.map(String.init)
      content.title = [suggestedName, line, content.url?.host].compactMap { $0 }
        .first { !$0.isEmpty && $0 != content.url?.absoluteString } ?? ""
    }
    return content
  }
}

private extension NSItemProvider {
  func value(for type: UTType) async throws -> NSSecureCoding? {
    guard hasItemConformingToTypeIdentifier(type.identifier) else { return nil }
    return try await withCheckedThrowingContinuation { continuation in
      loadItem(forTypeIdentifier: type.identifier, options: nil) { item, error in
        if let error { continuation.resume(throwing: error) }
        else { continuation.resume(returning: item) }
      }
    }
  }
}

extension SavedVault {
  var canReceiveClip: Bool {
    guard let url = try? resolve() else { return false }
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    return FileManager.default.isWritableFile(atPath: url.path)
  }

  /// Runs `body` on the vault's folder, inside its security scope.
  func withFolder<T>(_ body: (URL) throws -> T) throws -> T {
    let url = try resolve()
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    return try body(url)
  }

  /// Runs `body` on the vault's folder under file coordination: the app may be writing too.
  func coordinatedWrite<T>(_ body: (URL) throws -> T) throws -> T {
    try withFolder { url in
      var coordinationError: NSError?
      var result: Result<T, Error>?
      NSFileCoordinator().coordinate(writingItemAt: url, options: .forMerging, error: &coordinationError) { directory in
        result = Result { try body(directory) }
      }
      if let coordinationError { throw coordinationError }
      guard let result else { throw CocoaError(.fileWriteUnknown) }
      return try result.get()
    }
  }
}
