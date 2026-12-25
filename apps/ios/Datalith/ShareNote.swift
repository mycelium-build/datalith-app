import SwiftUI
import UniformTypeIdentifiers

struct ShareVault: Codable, Identifiable, Equatable {
  let id: String
  let name: String
  let location: String
  let bookmark: Data

  static var directory: URL? {
    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.build.mycelium.datalith")
  }

  static func publish(_ vaults: [ShareVault]) {
    guard let url = directory?.appending(path: "vaults.json") else { return }
    do {
      try JSONEncoder().encode(vaults).write(to: url, options: [.atomic, .completeFileProtection])
      var file = url
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try file.setResourceValues(values)
    } catch {
      // A stale list might still contain a removed grant.
      try? FileManager.default.removeItem(at: url)
    }
  }

  static func read(from directory: URL) throws -> [ShareVault] {
    try JSONDecoder().decode([ShareVault].self, from: Data(contentsOf: directory.appending(path: "vaults.json")))
      .filter { $0.id != "documentation" }
  }

  func session() throws -> ShareSession {
    guard id != "documentation" else { throw VaultError.ReadOnly }
    var stale = false
    let root = try URL(resolvingBookmarkData: bookmark, options: .withoutUI, bookmarkDataIsStale: &stale)
    guard root.startAccessingSecurityScopedResource() else { throw VaultError.Unavailable }
    let provider = Folder(root: root, shareDirectory: SharedFile.directory)
    guard try root.resourceValues(forKeys: [.isWritableKey]).isWritable != false else {
      throw VaultError.ReadOnly
    }
    return ShareSession(folder: provider)
  }
}

struct ShareDestination: Codable, Equatable {
  let id: String
  let folder: String

  static func last(in directory: URL) -> ShareDestination? {
    try? JSONDecoder().decode(Self.self, from: Data(contentsOf: directory.appending(path: "destination.json")))
  }

  func remember(in directory: URL) throws {
    try JSONEncoder().encode(self).write(
      to: directory.appending(path: "destination.json"), options: [.atomic, .completeFileProtection])
  }
}

final class ShareSession: MobileVault, @unchecked Sendable {
  private(set) var folder: Folder?

  convenience init(folder: Folder) {
    self.init(provider: folder, readOnly: false)
    self.folder = folder
  }
}

final class SharedFile {
  enum Failure: Error { case tooLarge }

  // Extension processes can run concurrently in the same temporary container.
  static let directory = stagingDirectory(in: .temporaryDirectory)

  static func stagingDirectory(in parent: URL) -> URL {
    parent.appending(component: "DatalithShares-" + UUID().uuidString, directoryHint: .isDirectory)
  }

  let originalName: String
  let name: String
  let url: URL
  var caption: String?
  private var attachments: [URL: String] = [:]

  init(source: URL) throws {
    let attributes = try source.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
    guard attributes.isRegularFile == true, attributes.isSymbolicLink == false,
      let size = attributes.fileSize, size >= 0 else { throw VaultError.Unavailable }
    guard size <= sharedFileLimitBytes() else { throw Failure.tooLarge }
    originalName = source.lastPathComponent
    name = safeSharedFilename(filename: originalName)
    url = Self.directory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: Self.directory, withIntermediateDirectories: true)
    do {
      try FileManager.default.copyItem(at: source, to: url)
      let copy = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
      guard copy.isRegularFile == true, copy.isSymbolicLink == false, copy.fileSize == size else {
        throw VaultError.Unavailable
      }
    } catch {
      try? FileManager.default.removeItem(at: url)
      throw error
    }
  }

  deinit { try? FileManager.default.removeItem(at: url) }

  private func readableText() throws -> Bool {
    let data = try Data(contentsOf: url, options: .alwaysMapped)
    return data.withUnsafeBytes { bytes in
      var input = bytes.bindMemory(to: UInt8.self).makeIterator()
      var decoder = UTF8()
      while true {
        switch decoder.decode(&input) {
        case .scalarValue(let scalar) where scalar.value != 0: continue
        case .emptyInput: return true
        default: return false
        }
      }
    }
  }

  func save(in vault: ShareSession, folder: String, title: String) throws -> String {
    let ext = (name as NSString).pathExtension.lowercased()
    let plain = UTType(filenameExtension: ext)?.conforms(to: .plainText) == true
      || ["md", "markdown", "txt", "todotxt"].contains(ext)
    guard let provider = vault.folder, invalidNameText(name: title) == nil else { throw VaultError.Unavailable }
    if plain, caption == nil, try readableText() {
      let kind: TextKey = ext == "todotxt" ? .newTasks : .newNote
      guard let leaf = childName(kind: kind, input: title) else { throw VaultError.Unavailable }
      let path = try vault.availableSharedPath(folder: folder, filename: leaf)
      try provider.publishShare(path: path, from: url)
      return path
    }
    let destination = provider.root.appending(path: folder, directoryHint: .isDirectory)
    let path: String
    if let previous = attachments[destination], try provider.matchesShare(path: previous, source: url) {
      path = previous
    } else {
      path = try vault.availableSharedPath(folder: folder, filename: name)
      try provider.publishShare(path: path, from: url)
      attachments[destination] = path
    }
    let link = sharedAttachmentMarkdown(filename: (path as NSString).lastPathComponent)
    let body = (caption.map { $0 + "\n\n" } ?? "") + link
    return try vault.saveSharedNote(folder: folder, title: title, content: body)
  }
}

private extension NSItemProvider {
  var isInlineImage: Bool {
    hasItemConformingToTypeIdentifier(UTType.image.identifier)
      && !hasItemConformingToTypeIdentifier(UTType.url.identifier)
      && !hasRepresentationConforming(toTypeIdentifier: UTType.image.identifier, fileOptions: .openInPlace)
  }
}

enum ShareContent {
  case body(String)
  case file(SharedFile)

  var preview: String {
    switch self {
    case .body(let body): return body
    case .file(let file): return (file.caption.map { $0 + "\n" } ?? "") + file.name
    }
  }

  func save(in vault: ShareSession, folder: String, title: String) throws -> String {
    switch self {
    case .body(let body):
      return try vault.saveSharedNote(folder: folder, title: title, content: body)
    case .file(let file):
      return try file.save(in: vault, folder: folder, title: title)
    }
  }

  static func load(_ providers: [NSItemProvider], itemText: [String] = []) async throws -> ShareContent {
    guard providers.count <= 2 else { throw VaultError.Unavailable }
    var parts: [String] = []
    var link: String?
    var file: SharedFile?
    var preview: NSItemProvider?
    for provider in providers {
      if provider.isInlineImage {
        guard preview == nil else { throw VaultError.Unavailable }
        preview = provider
        continue
      }
      switch try await load(provider) {
      case .body(let body):
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
          guard link == nil else { throw VaultError.Unavailable }
          link = body
        } else { parts.append(body) }
      case .file(let attachment):
        guard file == nil else { throw VaultError.Unavailable }
        file = attachment
      }
    }
    for text in itemText {
      let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
      if !value.isEmpty, value != file?.originalName, value != file?.name, value != link,
        !parts.contains(where: { $0.trimmingCharacters(in: .whitespacesAndNewlines) == value })
      { parts.append(text) }
    }
    if let link, !parts.contains(link) { parts.append(link) }
    if let preview {
      guard file == nil else { throw VaultError.Unavailable }
      let hasLink = link != nil || parts.contains { part in
        let url = URL(string: part.trimmingCharacters(in: .whitespacesAndNewlines))
        return ["https", "http"].contains(url?.scheme?.lowercased()) && url?.host != nil
      }
      if !hasLink {
        guard case .file(let photo) = try await load(preview) else { throw VaultError.Unavailable }
        file = photo
      }
    }
    if let file {
      if !parts.isEmpty {
        let ext = (file.name as NSString).pathExtension.lowercased()
        guard !["md", "markdown", "todotxt"].contains(ext) else { throw VaultError.Unavailable }
        file.caption = parts.joined(separator: "\n\n")
      }
      return .file(file)
    }
    guard !parts.isEmpty else { throw VaultError.Unavailable }
    return .body(parts.joined(separator: "\n\n"))
  }

  static func load(_ provider: NSItemProvider) async throws -> ShareContent {
    if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      let url = try await url(provider)
      guard url.isFileURL else { throw VaultError.Unavailable }
      let scoped = url.startAccessingSecurityScopedResource()
      defer { if scoped { url.stopAccessingSecurityScopedResource() } }
      return try .file(SharedFile(source: url))
    }
    if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
      let url = try await url(provider)
      guard !url.isFileURL else { throw VaultError.Unavailable }
      return .body(url.absoluteString)
    }
    if provider.canLoadObject(ofClass: NSString.self) {
      return try await withCheckedThrowingContinuation { continuation in
        provider.loadObject(ofClass: NSString.self) { item, error in
          if let body = item as? String, !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            continuation.resume(returning: .body(body))
          } else { continuation.resume(throwing: error ?? VaultError.Unavailable) }
        }
      }
    }
    guard let type = provider.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) == true })
    else { throw VaultError.Unavailable }
    return try await withCheckedThrowingContinuation { continuation in
      provider.loadFileRepresentation(forTypeIdentifier: type) { url, error in
        guard let url else { continuation.resume(throwing: error ?? VaultError.Unavailable); return }
        // The temporary URL belongs to the provider only for this callback.
        continuation.resume(with: Result { try .file(SharedFile(source: url)) })
      }
    }
  }

  private static func url(_ provider: NSItemProvider) async throws -> URL {
    try await withCheckedThrowingContinuation { continuation in
      provider.loadObject(ofClass: NSURL.self) { value, error in
        if let url = value as? URL { continuation.resume(returning: url) }
        else { continuation.resume(throwing: error ?? VaultError.Unavailable) }
      }
    }
  }
}

struct ShareNote: View {
  let directory: URL
  let providers: [NSItemProvider]
  var itemText: [String] = []
  let complete: (Bool) -> Void
  @Environment(\.colorScheme) private var scheme
  @State private var content: ShareContent?
  @State private var vaults: [ShareVault] = []
  @State private var selected = ""
  @State private var folders: [String] = []
  @State private var folder = ""
  @State private var title = ""
  @State private var error: String?
  @State private var saving = false
  @State private var busy = true

  var body: some View {
    let colors = palette(dark: scheme == .dark)
    NavigationStack {
      Form {
        Section {
          TextField(text(key: .noteTitle), text: $title)
          if let content {
            Label {
              Text(content.preview).lineLimit(3).foregroundStyle(.secondary)
            } icon: { Pixel("link") }
          }
        } header: { Text(text(key: .noteTitle)) }
        if !vaults.isEmpty {
          Picker(text(key: .vault), selection: $selected) {
            ForEach(vaults) { item in
              let duplicate = vaults.contains { $0.id != item.id && $0.name == item.name }
              Text(duplicate ? item.location + "/" + item.name : item.name).tag(item.id)
            }
          }
          if !folders.isEmpty {
            Picker(text(key: .folder), selection: $folder) {
              ForEach(folders, id: \.self) { path in
                Text(path.isEmpty ? text(key: .vaultRoot) : path).tag(path)
              }
            }
          }
        }
        if busy || saving { ProgressView() }
        if let error { Text(error) }
        else if !title.isEmpty, let issue = invalidNameText(name: title) { Text(issue) }
      }
      .navigationTitle(text(key: .newNote)).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(text(key: .cancel)) { complete(false) }.disabled(saving)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button(text(key: .save), action: save)
            .disabled(busy || saving || content == nil || !folders.contains(folder) || invalidNameText(name: title) != nil)
        }
      }
      .disabled(saving)
    }
    .tint(Color(rgba: colors.accent))
    .interactiveDismissDisabled(saving)
    .task {
      do {
        let incoming = try await ShareContent.load(providers, itemText: itemText)
        let suggested = providers.compactMap { provider in
          if case .body = incoming, provider.isInlineImage { return nil as String? }
          return provider.suggestedName
        }.first ?? ""
        title = sharedNoteTitle(title: suggested, content: incoming.preview)
        content = incoming
        vaults = try ShareVault.read(from: directory)
        guard let first = vaults.first else { throw VaultError.Unavailable }
        let last = ShareDestination.last(in: directory)
        selected = vaults.first { $0.id == last?.id }?.id ?? first.id
      } catch SharedFile.Failure.tooLarge {
        busy = false
        self.error = text(key: .sharedFileTooLarge)
      } catch {
        busy = false
        self.error = text(key: content == nil ? .unsupported : .shareNeedsVault)
      }
    }
    .task(id: selected) {
      guard let vault = vaults.first(where: { $0.id == selected }) else { return }
      busy = true
      error = nil
      folders = []
      do {
        let paths = try await Task.detached {
          try vault.session().entries().filter(\.folder).map(\.path)
        }.value
        guard !Task.isCancelled else { return }
        folders = [""] + paths
        let last = ShareDestination.last(in: directory)
        folder = last.flatMap { $0.id == selected && paths.contains($0.folder) ? $0.folder : nil } ?? ""
      } catch {
        guard !Task.isCancelled else { return }
        self.error = text(key: .shareNeedsVault)
      }
      busy = false
    }
  }

  private func save() {
    guard !saving, let content, let vault = vaults.first(where: { $0.id == selected }),
      folders.contains(folder) else { return }
    saving = true
    let target = ShareDestination(id: selected, folder: folder)
    Task { [title] in
      do {
        try await Task.detached { [directory] in
          guard try ShareVault.read(from: directory).contains(vault) else { throw VaultError.Unavailable }
          _ = try content.save(in: vault.session(), folder: target.folder, title: title)
          try? target.remember(in: directory)
        }.value
        complete(true)
      } catch {
        self.error = text(key: .saveFailed)
        saving = false
      }
    }
  }
}
