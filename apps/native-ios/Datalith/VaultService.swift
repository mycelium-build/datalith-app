import Foundation
import ImageIO
import UIKit

struct SavedVault: Codable, Identifiable {
  let id: String
  let name: String
  let bookmark: Data

  func resolve() throws -> URL {
    var stale = false
    return try URL(
      resolvingBookmarkData: bookmark, options: [.withoutUI],
      relativeTo: nil, bookmarkDataIsStale: &stale)
  }
}

final class CatalogEvents: CatalogListener {
  let receive: @Sendable ([String], Bool) -> Void
  init(_ receive: @escaping @Sendable ([String], Bool) -> Void) { self.receive = receive }

  func changed(paths: [String], structureChanged: Bool) { receive(paths, structureChanged) }
}

/// The security scope and catalog have the same lifetime, including outstanding saves.
actor VaultService {
  let url: URL
  private let scoped: Bool
  private var vault: Vault?
  private var listener: CatalogEvents?
  private var observation: DocumentObservation?

  init(url: URL) {
    self.url = url
    scoped = url.startAccessingSecurityScopedResource()
  }

  deinit { if scoped { url.stopAccessingSecurityScopedResource() } }

  func open(events: CatalogEvents) throws -> (String, Bool, [TreeNode]) {
    let data = try FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask,
      appropriateFor: nil, create: true)
    let session = try Vault.open(root: url.path, appDataDir: data.path)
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
    guard let path, let listener else {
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
          let source = CGImageSourceCreateWithURL(file as CFURL, nil)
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
  func render(_ text: String) -> [Block] { renderMarkdown(text: text) }
  func write(_ text: String, to path: String) throws {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    try vault.write(path: path, text: text)
  }
}
