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

  func session() throws -> MobileVault {
    guard id != "documentation" else { throw VaultError.ReadOnly }
    var stale = false
    let root = try URL(resolvingBookmarkData: bookmark, options: .withoutUI, bookmarkDataIsStale: &stale)
    guard root.startAccessingSecurityScopedResource() else { throw VaultError.Unavailable }
    let provider = Folder(root: root)
    guard try root.resourceValues(forKeys: [.isWritableKey]).isWritable != false else {
      throw VaultError.ReadOnly
    }
    return MobileVault(provider: provider, readOnly: false)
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

enum ShareContent {
  case body(String)
  case file(String, Data, isText: Bool)

  var preview: String {
    switch self {
    case .body(let body): return body
    case .file(let name, _, _): return name
    }
  }

  func save(in vault: MobileVault, folder: String, title: String) throws -> String {
    switch self {
    case .body(let body):
      return try vault.saveSharedNote(folder: folder, title: title, content: body)
    case .file(let name, let data, let isText):
      return try vault.saveSharedFile(folder: folder, title: title, filename: name, data: data, isText: isText)
    }
  }

  static func load(_ provider: NSItemProvider) async throws -> ShareContent {
    if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      let url = try await url(provider)
      guard url.isFileURL else { throw VaultError.Unavailable }
      let scoped = url.startAccessingSecurityScopedResource()
      defer { if scoped { url.stopAccessingSecurityScopedResource() } }
      return try file(at: url)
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
        continuation.resume(with: Result { try file(at: url) })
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

  private static func file(at url: URL) throws -> ShareContent {
    let type = UTType(filenameExtension: url.pathExtension)
    let plain = type?.conforms(to: .plainText) == true
      || ["md", "txt", "todotxt"].contains(url.pathExtension.lowercased())
    return .file(url.lastPathComponent, try Data(contentsOf: url), isText: plain)
  }
}

struct ShareNote: View {
  let directory: URL
  let providers: [NSItemProvider]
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
        guard providers.count == 1, let provider = providers.first else { throw VaultError.Unavailable }
        let incoming = try await ShareContent.load(provider)
        let suggested = provider.suggestedName ?? ""
        title = sharedNoteTitle(title: suggested, content: incoming.preview)
        content = incoming
        vaults = try ShareVault.read(from: directory)
        guard let first = vaults.first else { throw VaultError.Unavailable }
        let last = ShareDestination.last(in: directory)
        selected = vaults.first { $0.id == last?.id }?.id ?? first.id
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
