import Foundation
import UniformTypeIdentifiers
import UIKit
#if SHARE_TESTS
import DatalithDuo
#endif

struct IncomingShare {
  let title: String
  let text: String
  var attachment: Attachment?
  var page: Page?

  enum Page {
    case load(URL)
    case captured(properties: [String: String], content: String)
    case linkOnly
  }

  static func processed(_ result: [String: Any], suggested: String) -> Self? {
    guard let address = webAddress(result["url"] as? String ?? "") else { return nil }
    let name = result["title"] as? String ?? suggested
    let title = sharedNoteTitle(title: name, content: address)
    guard let properties = result["properties"] as? [String: String],
      let body = result["content"] as? String, !body.isEmpty, body.utf8.count <= 4_000_000
    else { return Self(title: title, text: address, page: .linkOnly) }
    return Self(title: title, text: address, page: .captured(properties: properties, content: body))
  }

  private static func link(_ address: String, suggested: String) -> Self {
    Self(title: sharedNoteTitle(title: suggested, content: address), text: address,
      page: URL(string: address).map(Page.load))
  }

  struct Attachment {
    let name: String
    let bytes: Data
    let isText: Bool
    let isImage: Bool
  }

  static func read(_ items: [NSExtensionItem]) async throws -> Self {
    let providers = items.flatMap { $0.attachments ?? [] }
    let suggested = items.compactMap { $0.attributedTitle?.string }.first ?? ""
    let attributed = items.compactMap { $0.attributedContentText?.string }.first ?? ""
    let text = await sharedText(attributed, providers)
    if let page = await webPage(providers, suggested: suggested) {
      guard case .load = page.page, !text.isEmpty, webAddress(text) == nil,
        text != suggested, text != page.title else { return page }
      let content = text.contains(page.text) ? text : text + "\n\n" + page.text
      return Self(title: page.title, text: content)
    }
    if let address = webAddress(text) {
      return link(address, suggested: suggested)
    }
    for provider in providers {
      if let file = try await provider.attachment() {
        let name = (file.name as NSString).deletingPathExtension
        return IncomingShare(title: sharedNoteTitle(title: suggested, content: name), text: text, attachment: file)
      }
    }
    guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw VaultError.Unavailable }
    return IncomingShare(title: sharedNoteTitle(title: suggested, content: text), text: text)
  }

  private static func sharedText(_ attributed: String, _ providers: [NSItemProvider]) async -> String {
    var text = attributed
    for provider in providers {
      if !text.isEmpty && webAddress(text) == nil { break }
      if let value = try? await provider.plainText(), !value.isEmpty,
        !value.lowercased().hasPrefix("file:") { text = value }
    }
    return text.lowercased().hasPrefix("file:") ? "" : text
  }

  private static func webPage(_ providers: [NSItemProvider], suggested: String) async -> Self? {
    for provider in providers {
      if let result = try? await provider.page(), let page = processed(result, suggested: suggested) {
        return page
      }
    }
    for provider in providers {
      if let link = try? await provider.link(), let address = webAddress(link.absoluteString) {
        let title = suggested.isEmpty ? provider.suggestedName ?? "" : suggested
        return Self.link(address, suggested: title)
      }
    }
    return nil
  }

  private static func webAddress(_ value: String) -> String? {
    let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let url = URL(string: trimmed), let scheme = url.scheme?.lowercased(),
      ["https", "http"].contains(scheme), url.host != nil, !trimmed.contains(where: \.isWhitespace)
    else { return nil }
    return url.absoluteString
  }

  func save(in vault: MobileVault, folder: String, title: String, caption: String) throws {
    if case let .captured(properties, content) = page {
      _ = try vault.saveWebClip(folder: folder, title: title, properties: properties, content: content)
    } else if let attachment {
      _ = try vault.saveSharedFile(folder: folder, title: title, filename: attachment.name, data: attachment.bytes,
        isText: attachment.isText, caption: caption)
    } else {
      _ = try vault.saveSharedNote(folder: folder, title: title, content: text)
    }
  }
}

private extension NSItemProvider {
  func page() async throws -> [String: Any]? {
    let type = UTType.propertyList.identifier
    guard hasItemConformingToTypeIdentifier(type) else { return nil }
    let bytes: Data = try await withCheckedThrowingContinuation { continuation in
      _ = loadDataRepresentation(for: .propertyList) { data, error in
        if let data { continuation.resume(returning: data) }
        else { continuation.resume(throwing: error ?? VaultError.Unavailable) }
      }
    }
    // Safari sends the preprocessing result as an archived dictionary.
    let info = try NSKeyedUnarchiver.unarchivedObject(
      ofClasses: [NSDictionary.self, NSString.self], from: bytes
    ) as? [String: Any]
    return info?[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: Any]
  }

  func link() async throws -> URL? {
    try await object(NSURL.self) as URL?
  }

  func plainText() async throws -> String? {
    try await object(NSString.self) as String?
  }

  func object<T: NSObject & NSItemProviderReading>(_ type: T.Type) async throws -> T? {
    guard canLoadObject(ofClass: type) else { return nil }
    return try await withCheckedThrowingContinuation { continuation in
      loadObject(ofClass: type) { item, error in
        if let error { continuation.resume(throwing: error) }
        else { continuation.resume(returning: item as? T) }
      }
    }
  }

  func attachment() async throws -> IncomingShare.Attachment? {
    let types = registeredTypeIdentifiers.compactMap { UTType($0) }
    if let type = types.first(where: { $0.conforms(to: .image) }) {
      return try await representation(type)
    }
    if types.contains(.fileURL), let url = try await link(), url.isFileURL {
      return try Self.read(url, name: url.lastPathComponent)
    }
    if let type = types.first(where: { $0.conforms(to: .content) && !$0.conforms(to: .text) && !$0.conforms(to: .url) }) {
      return try await representation(type)
    }
    return nil
  }

  func representation(_ type: UTType) async throws -> IncomingShare.Attachment {
    let suggested = suggestedName
    return try await withCheckedThrowingContinuation { continuation in
      loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
        do {
          guard let url else { throw error ?? VaultError.Unavailable }
          var name = suggested ?? url.lastPathComponent
          if (name as NSString).pathExtension.isEmpty, let ext = type.preferredFilenameExtension {
            name += "." + ext
          }
          continuation.resume(returning: try Self.read(url, name: name))
        } catch { continuation.resume(throwing: error) }
      }
    }
  }

  static func read(_ url: URL, name: String) throws -> IncomingShare.Attachment {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let handle = try FileHandle(forReadingFrom: url)
    defer { try? handle.close() }
    let limit = Int(sharedFileLimitBytes())
    guard let bytes = try handle.read(upToCount: limit + 1), bytes.count <= limit else { throw VaultError.Unavailable }
    let type = UTType(filenameExtension: (name as NSString).pathExtension)
    return IncomingShare.Attachment(name: name, bytes: bytes, isText: type?.conforms(to: .text) == true,
      isImage: type?.conforms(to: .image) == true)
  }
}
