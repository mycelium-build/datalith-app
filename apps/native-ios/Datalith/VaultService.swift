import Foundation
import ImageIO
import UIKit

struct SavedVault: Codable, Identifiable {
  let id: String
  let name: String
  let bookmark: Data

  func resolve() throws -> URL {
    var stale = false
    let url = try URL(
      resolvingBookmarkData: bookmark, options: [.withoutUI],
      relativeTo: nil, bookmarkDataIsStale: &stale)
    guard !stale else { throw CocoaError(.fileReadNoSuchFile) }
    return url
  }
  var available: Bool {
    guard let url = try? resolve() else { return false }
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    return FileManager.default.fileExists(atPath: url.path)
  }

}

final class CatalogEvents: CatalogListener {
  let receive: @Sendable ([String], Bool) -> Void
  init(_ receive: @escaping @Sendable ([String], Bool) -> Void) { self.receive = receive }

  func changed(paths: [String], structureChanged: Bool) { receive(paths, structureChanged) }
}

/// The security scope and catalog have the same lifetime, including outstanding saves.
actor VaultService {
  static let documentation = URL(fileURLWithPath: "/datalith-embedded:/documentation")
  let url: URL
  private let scoped: Bool
  private var vault: Vault?
  private var listener: CatalogEvents?
  private var observation: DocumentObservation?

  init(url: URL) {
    self.url = url
    scoped = url != Self.documentation && url.startAccessingSecurityScopedResource()
  }

  deinit { if scoped { url.stopAccessingSecurityScopedResource() } }

  func open(events: CatalogEvents) throws -> (String, Bool, [TreeNode]) {
    let data = try FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask,
      appropriateFor: nil, create: true)
    let session = try Vault.open(
      root: url == Self.documentation ? "datalith-embedded:/documentation" : url.path,
      appDataDir: data.path)
    try session.subscribe(listener: events)
    let tree = try session.tree()
    vault = session
    listener = events
    return (session.name(), session.writable(), tree)
  }

  func bookmark(id: String) throws -> SavedVault {
    try SavedVault(
      id: id, name: url.lastPathComponent,
      bookmark: url.bookmarkData(
        options: [.minimalBookmark], includingResourceValuesForKeys: nil,
        relativeTo: nil))
  }

  func tree() throws -> [TreeNode] { try vault?.tree() ?? [] }
  func search(_ query: String) -> [SearchHit] { vault?.search(query: query) ?? [] }
  func resolve(_ target: String) -> String? { vault?.resolve(target: target) }
  func observe(_ path: String?) {
    guard url != Self.documentation, let path, let listener else {
      observation = nil
      return
    }
    observation = DocumentObservation(file: url.appendingPathComponent(path)) { [weak self] in
      Task { await self?.documentChanged(path, listener: listener) }
    }
  }

  private func documentChanged(_ path: String, listener: CatalogEvents) {
    // The catalog's original vnode can disappear on an atomic save. Reconcile this
    // path so the next search includes edits to the replacement, even after navigation.
    try? vault?.refresh(path: path)
    listener.changed(paths: [path], structureChanged: false)
  }

  func read(_ path: String) throws -> (String, [Block]) {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    let text = try vault.read(path: path)
    return (text, renderMarkdown(text: text))
  }
  func images(in blocks: [Block], note: String) -> [String: UIImage] {
    let root = url.resolvingSymlinksInPath().standardizedFileURL
    let parent = root.appendingPathComponent(note).deletingLastPathComponent()
    var images: [String: UIImage] = [:]
    for span in blocks.flatMap(\.spans) where span.image {
      guard let target = span.target, images[target] == nil else { continue }
      let name = target.removingPercentEncoding ?? target
      var candidates = [parent.appendingPathComponent(name), root.appendingPathComponent(name)]
      if let resolved = vault?.resolve(target: name) {
        candidates.append(root.appendingPathComponent(resolved))
      }
      for candidate in candidates {
        let file = candidate.resolvingSymlinksInPath().standardizedFileURL
        guard file.path.hasPrefix(root.path + "/"),
          let source = imageSource(file, root: root)
        else { continue }
        let options: [CFString: Any] = [
          kCGImageSourceCreateThumbnailFromImageAlways: true,
          kCGImageSourceCreateThumbnailWithTransform: true,
          kCGImageSourceThumbnailMaxPixelSize: 1400,
        ]
        if let bitmap = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) {
          images[target] = UIImage(cgImage: bitmap)
          break
        }
      }
    }
    return images
  }
  private func imageSource(_ file: URL, root: URL) -> CGImageSource? {
    if url == Self.documentation {
      let key = String(file.path.dropFirst(root.path.count + 1))
      guard let data = try? vault?.readBytes(path: key) else { return nil }
      return CGImageSourceCreateWithData(data as CFData, nil)
    }
    return CGImageSourceCreateWithURL(file as CFURL, nil)
  }

  func perform(_ action: FileAction) throws -> FileResult {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    switch action {
    case .create(let parent, let name, let kind):
      return .created(try vault.create(parent: parent, name: name, kind: kind), kind)
    case .relocate(let path, let parent, let filename):
      return .relocated(path, try vault.relocate(key: path, parent: parent, filename: filename))
    case .duplicate(let path):
      _ = try vault.duplicate(key: path)
      return .duplicated
    case .delete(let path):
      return .deleted(path, try vault.delete(key: path))
    case .restore(let item, let reopen):
      try vault.restore(item: item)
      return .restored(reopen)
    }
  }
  func render(_ text: String) -> [Block] { renderMarkdown(text: text) }
  func write(_ text: String, to path: String) throws {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    try vault.write(path: path, text: text)
  }
}
