import Foundation
import ImageIO
import UIKit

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
  private var plainEncoding: (path: String, encoding: String.Encoding, prefix: Data)?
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
        options: [], includingResourceValuesForKeys: nil,
        relativeTo: nil))
  }

  func tree() throws -> [TreeNode] { try vault?.tree() ?? [] }
  func isIndexing() -> Bool { vault?.isIndexing() ?? false }
  func search(_ query: String) -> [SearchHit] { vault?.search(query: query) ?? [] }
  func resolve(_ authored: String, from file: String) -> String? {
    let target = String(authored.prefix(while: { $0 != "#" }))
    guard !target.isEmpty else { return nil }
    if target.hasPrefix("./") || target.hasPrefix("../") {
      let parent = url.appendingPathComponent(file).deletingLastPathComponent()
      let candidate = parent.appendingPathComponent(target).standardizedFileURL.path
      let prefix = url.standardizedFileURL.path + "/"
      if candidate.hasPrefix(prefix),
        let relative = vault?.resolve(target: String(candidate.dropFirst(prefix.count)))
      {
        return relative
      }
    }
    return vault?.resolve(target: target)
  }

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

  func refreshNewNotes(known: Set<String>) throws -> [TreeNode] {
    let tree = try self.tree()
    // Clips arrive at the root. The watcher may already have indexed them while active.
    for node in tree where node.kind == .note && !known.contains(node.path) {
      try vault?.refresh(path: node.path)
    }
    return tree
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

  func read(_ path: String, markdown: Bool) throws -> (String?, [Block]) {
    guard let vault else { throw CocoaError(.fileNoSuchFile) }
    if !markdown {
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
      guard let decoded, !decoded.utf8.contains(0) else { return (nil, []) }
      plainEncoding = (path, encoding, Data(signature))
      return (decoded, [])
    }
    let text = try vault.read(path: path)
    return (text, renderMarkdown(text: text))
  }
  func unresolvedLinks(in blocks: [Block], note: String) -> Set<String> {
    let inline = blocks.flatMap(\.spans).filter { $0.wiki && !$0.image }.compactMap(\.target)
    let properties = blocks.flatMap(\.properties).flatMap(\.values).compactMap { value -> String? in
      guard case .link(_, let target) = value, URL(string: target)?.scheme == nil else {
        return nil
      }
      return target
    }
    return Set(inline + properties).filter {
      resolve($0.removingPercentEncoding ?? $0, from: note) == nil
    }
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
