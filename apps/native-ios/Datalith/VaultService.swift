import Foundation
import ImageIO
import UIKit

final class CatalogEvents: CatalogListener {
  let receive: @Sendable ([String], Bool) -> Void
  init(_ receive: @escaping @Sendable ([String], Bool) -> Void) { self.receive = receive }

  func changed(paths: [String], structureChanged: Bool) { receive(paths, structureChanged) }
}

/// The old namespace's vault over the session the core opened (the legacy bridge, until X1). The
/// core holds the folder's security scope and the catalog; this wraps them for the screens not
/// moved yet.
actor VaultService {
  /// The embedded documentation's stand-in: it has no folder on disk.
  static let documentation = URL(fileURLWithPath: "/datalith-embedded:/documentation")
  let url: URL
  private var plainEncoding: (path: String, encoding: String.Encoding, prefix: Data)?
  private var vault: Vault?
  private var listener: CatalogEvents?
  private var observation: DocumentObservation?

  init(vault: Vault) {
    let root = vault.root()
    url = FileManager.default.fileExists(atPath: root)
      ? URL(fileURLWithPath: root) : Self.documentation
    self.vault = vault
  }

  /// Listens to the catalog's changes; returns the tree.
  func subscribe(events: CatalogEvents) throws -> [TreeNode] {
    try vault?.subscribe(listener: events)
    listener = events
    return try tree()
  }

  func tree() throws -> [TreeNode] { try vault?.tree() ?? [] }
  func isIndexing() -> Bool { vault?.isIndexing() ?? false }
  func search(_ query: String) -> [SearchHit] { vault?.search(query: query) ?? [] }
  func evaluateBase(_ path: String, selected: String?, metrics: BaseMetrics) throws -> ([BaseViewInfo], String?, BaseState) {
    guard let base = try vault?.openBase(path: path) else { throw CocoaError(.fileNoSuchFile) }
    let views = try base.views()
    let name = views.first(where: { $0.name == selected })?.name ?? views.first?.name
    let result = base.evaluate(name: name ?? "", metrics: metrics)
    return (views, name, result)
  }

  func editBase(_ path: String, view: String, cell: BaseCellID, text: String) throws {
    guard let base = try vault?.openBase(path: path) else { throw CocoaError(.fileNoSuchFile) }
    try base.editCell(viewName: view, path: cell.path, property: cell.property, text: text)
  }

  func moveCard(in path: String, view: String, card: String, column: String) throws -> String {
    guard let base = try vault?.openBase(path: path) else { throw CocoaError(.fileNoSuchFile) }
    return try base.moveCard(viewName: view, path: card, columnRawJson: column)
  }

  func createCard(in path: String, view: String, column: String, title: String) throws {
    guard let base = try vault?.openBase(path: path) else { throw CocoaError(.fileNoSuchFile) }
    _ = try base.createCard(viewName: view, columnRawJson: column, title: title)
  }

  func fileKind(_ path: String) throws -> NodeKind {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    return try vault.fileKind(path: path)
  }

  func image(_ path: String) throws -> UIImage {
    guard let vault, let image = UIImage(data: try vault.readBytes(path: path)) else {
      throw CocoaError(.fileReadCorruptFile)
    }
    return image
  }

  func shareFile(_ path: String) throws -> SharedFile {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    let markdown = try vault.fileKind(path: path) == .note
    let text = markdown ? try vault.read(path: path) : nil
    if url != Self.documentation {
      return SharedFile(url: url.appendingPathComponent(path), text: text)
    }
    let bytes = try vault.readBytes(path: path)
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let export = directory.appendingPathComponent(path.filename)
    let file = SharedFile(url: export, text: text, temporaryDirectory: directory)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    try bytes.write(to: export, options: .atomic)
    return file
  }

  func cover(_ path: String) -> UIImage? {
    guard let bytes = try? vault?.readBytes(path: path),
      let source = CGImageSourceCreateWithData(bytes as CFData, nil),
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: 720
      ] as CFDictionary) else { return nil }
    return UIImage(cgImage: image)
  }

  func suggestions(_ query: String, from file: String) -> [Suggestion] {
    vault?.suggest(prefix: query, current: file) ?? []
  }

  func insertionTarget(for item: Suggestion) -> String? {
    vault?.wikiLinkTarget(path: item.path, label: item.label)
  }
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

  /// A todo list's or a Base definition's text, in the encoding it was found in (`write` keeps
  /// it); nil when it is not text.
  func text(_ path: String) throws -> String? {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    do {
      let bytes = try vault.readBytes(path: path)
      let signatures: [(String.Encoding, [UInt8])] = [
        (.utf32LittleEndian, [0xff, 0xfe, 0, 0]), (.utf32BigEndian, [0, 0, 0xfe, 0xff]),
        (.utf16LittleEndian, [0xff, 0xfe]), (.utf16BigEndian, [0xfe, 0xff]),
        (.utf8, [0xef, 0xbb, 0xbf]),
      ]
      var (encoding, signature) = signatures.first { bytes.starts(with: $0.1) } ?? (.utf8, [])
      let payload = bytes.dropFirst(signature.count)
      var decoded = String(data: payload, encoding: encoding)
      if decoded == nil, signature.isEmpty, !bytes.contains(0) {
        var detected: NSString?
        let candidate = String.Encoding(
          rawValue: NSString.stringEncoding(
            for: bytes,
            encodingOptions: [.allowLossyKey: false], convertedString: &detected,
            usedLossyConversion: nil))
        if let text = detected as String?, text.data(using: candidate) == bytes {
          decoded = text
          encoding = candidate
        }
      }
      guard let decoded, !decoded.utf8.contains(0) else { return nil }
      plainEncoding = (path, encoding, Data(signature))
      return decoded
    }
  }
  /// An image of the vault for the reader, at most 1400 pixels on its longer side (the old
  /// loader, until the core's data plane in S9C).
  func picture(_ path: String) -> UIImage? {
    guard let bytes = try? vault?.readBytes(path: path),
      let source = CGImageSourceCreateWithData(bytes as CFData, nil)
    else { return nil }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: 1400,
    ]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map {
      UIImage(cgImage: $0)
    }
  }

  func write(_ text: String, to path: String) throws {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    if let format = plainEncoding, format.path == path {
      guard let bytes = text.data(using: format.encoding) else {
        throw CocoaError(.fileWriteInapplicableStringEncoding)
      }
      try vault.writeBytes(path: path, bytes: format.prefix + bytes)
    } else {
      try vault.write(path: path, text: text)
    }
  }
}
