import Foundation
import Observation
import UIKit

struct Recent: Codable, Identifiable {
  let id: String
  let name: String
  let location: String
  let bookmark: Data

  var displayLocation: String {
    if location == "File Provider Storage" {
      return text(key: UIDevice.current.userInterfaceIdiom == .pad ? .localTablet : .localPhone)
    }
    return UUID(uuidString: location) == nil && !location.isEmpty ? location : text(key: .files)
  }
}

@Observable final class Vault {
  var name = ""
  var entries: [Entry] = []
  var current: Entry?
  var source = ""
  var query = ""
  var passage: Passage?
  private var opening: Task<Void, Never>?
  var history: [Entry] = []
  var forward: [Entry] = []
  var expanded: Set<String> = []
  var drawer = false
  var error: String?
  var failedSave = 0
  var editing = false
  var adding = false
  var composing: Bool { editing || adding }
  var recents =
    (try? JSONDecoder().decode(
      [Recent].self, from: UserDefaults.standard.data(forKey: "recents") ?? Data())) ?? []
  {
    didSet { UserDefaults.standard.set(try? JSONEncoder().encode(recents), forKey: "recents") }
  }
  private var root: URL?
  private var core: MobileVault?
  private(set) var catalog: MobileCatalog?
  private(set) var indexState = IndexState.loading
  private var indexing: Task<Void, Never>?

  func refreshIndex() {
    guard !name.isEmpty else { return }
    let session = core
    let identity = activeID
    let previous = catalog
    indexing?.cancel()
    indexState = .loading
    indexing = Task { @MainActor in
      do {
        let (index, tree) = try await Task.detached {
          if let previous {
            if session != nil { try previous.refresh() }
            return (previous, try session?.entries())
          }
          if let session, let identity {
            return (try session.openCatalog(identity: identity), try session.entries())
          }
          return (try documentationCatalog(), nil)
        }.value
        guard !Task.isCancelled else { return }
        catalog = index
        if let tree { entries = tree }
        while index.state() == .loading {
          try await Task.sleep(for: .milliseconds(50))
        }
        if !Task.isCancelled { indexState = index.state() }
      } catch {
        if !Task.isCancelled { indexState = .error }
      }
    }
  }

  private(set) var readOnly = true
  var activeID: String? { root?.path }
  var files: [String] { entries.filter(\.readable).map(\.path) }

  func close() {
    indexing?.cancel()
    opening?.cancel()
    query = ""
    passage = nil
    catalog = nil
    core = nil
    readOnly = true
    root = nil
    name = ""
    current = nil
    source = ""
    entries = []
    history = []
    forward = []
    expanded = []
    drawer = false
  }

  func documentation() {
    close()
    let welcome = openDocumentation()
    name = welcome.vault
    entries = fileTree(files: documentationPaths(), folders: [])
    current = entries.first { $0.path == "Welcome.md" }
    source = welcome.text
    refreshIndex()
  }

  func reopen(_ recent: Recent) {
    do {
      var stale = false
      let url = try URL(resolvingBookmarkData: recent.bookmark, bookmarkDataIsStale: &stale)
      open(url)
    } catch { self.error = error.localizedDescription }
  }

  func open(_ url: URL) {
    guard url.startAccessingSecurityScopedResource() else {
      error = text(key: .unavailable)
      return
    }
    let provider = Folder(root: url)
    do {
      let parent = url.deletingLastPathComponent()
      let recent = Recent(
        id: url.path, name: url.lastPathComponent,
        location: FileManager.default.displayName(atPath: parent.path),
        bookmark: try url.bookmarkData(options: .minimalBookmark))
      let locked = try url.resourceValues(forKeys: [.isWritableKey]).isWritable == false
      let session = MobileVault(provider: provider, readOnly: locked)
      let tree = try session.entries()
      close()
      core = session
      readOnly = locked
      root = url
      name = recent.name
      entries = tree
      recents = [recent] + recents.filter { $0.id != recent.id }
      drawer = true
      refreshIndex()
    } catch {
      self.error = error.localizedDescription
    }
  }

  static func read(_ entry: Entry, core: MobileVault?) throws -> String {
    if let core { return try core.readText(path: entry.path) }
    guard let value = documentationFile(name: entry.path) else {
      throw CocoaError(.fileReadNoSuchFile)
    }
    return value
  }

  func select(_ entry: Entry, travel: Int = 0, hit: RankedHit? = nil) {
    opening?.cancel()
    let session = core
    opening = Task { @MainActor in
      do {
        let value = try await Task.detached { try Self.read(entry, core: session) }.value
        guard !Task.isCancelled, !composing else { return }
        passage = hit.map { Passage(hit: $0, query: query) }
        if let current, current != entry {
          if travel < 0 {
            forward.append(current)
            history.removeLast()
          } else {
            history.append(current)
            if travel > 0 { forward.removeLast() } else { forward = [] }
          }
        }
        source = value
        current = entry
        var parent = entry.parent
        while !parent.isEmpty {
          expanded.insert(parent)
          parent = (parent as NSString).deletingLastPathComponent
        }
        drawer = false
      } catch { if !Task.isCancelled { self.error = error.localizedDescription } }
    }
  }

  func follow(_ target: String) {
    let path = linkPath(files: files, current: current?.path ?? "", target: target)
    if let entry = entries.first(where: { $0.path == path }) {
      select(entry)
    } else {
      error = text(key: .unavailable)
    }
  }

  @discardableResult func save(_ value: String) -> Bool {
    guard let core, let current else { return false }
    do {
      try core.save(path: current.path, expected: source, data: value)
      source = value
      refreshIndex()
      return true
    } catch {
      failedSave += 1
      self.error = text(key: (error as? VaultError) == .Conflict ? .conflict : .unavailable)
      return false
    }
  }

  func create(_ kind: TextKey, name: String) {
    guard let core else { return }
    do {
      let child = try core.createItem(parent: "", kind: kind, name: name)
      entries = try core.entries()
      refreshIndex()
      if let entry = entries.first(where: { $0.path == child && $0.readable }) { select(entry) }
    } catch { self.error = text(key: .unavailable) }
  }
}

private final class Folder: DocumentProvider {
  let root: URL
  init(root: URL) { self.root = root }
  deinit { root.stopAccessingSecurityScopedResource() }

  private func url(_ path: String) throws -> URL {
    var item = root
    for part in path.split(separator: "/") {
      item.append(component: String(part))
      if (try? item.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == true {
        throw VaultError.Unavailable
      }
    }
    guard item.resolvingSymlinksInPath().path.hasPrefix(root.resolvingSymlinksInPath().path + "/")
    else { throw VaultError.Unavailable }
    return item
  }

  func list() throws -> [DocumentInfo] {
    var entries: [DocumentInfo] = []
    func visit(_ dir: URL, prefix: String) throws {
      let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .isRegularFileKey]
      for child in try FileManager.default.contentsOfDirectory(
        at: dir, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles)
      {
        let info = try child.resourceValues(forKeys: keys)
        if info.isSymbolicLink == true { continue }
        let path = prefix + child.lastPathComponent
        if info.isDirectory == true {
          entries.append(DocumentInfo(path: path, folder: true))
          try visit(child, prefix: path + "/")
        } else if info.isRegularFile == true {
          entries.append(DocumentInfo(path: path, folder: false))
        }
      }
    }
    try visit(root, prefix: "")
    return entries
  }

  func read(path: String) throws -> Data {
    try Data(contentsOf: url(path))
  }

  func write(path: String, expected: Data, data: Data) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      writingItemAt: try url(path), options: .forReplacing,
      error: &coordination
    ) { item in
      result = Result {
        guard try Data(contentsOf: item) == expected else { throw VaultError.Conflict }
        try data.write(to: item, options: .atomic)
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  func create(path: String, folder: Bool, data: Data) throws {
    let item = try url(path)
    if folder {
      try FileManager.default.createDirectory(at: item, withIntermediateDirectories: false)
    } else {
      try data.write(to: item, options: .withoutOverwriting)
    }
  }

  func rename(from: String, to: String) throws {
    try FileManager.default.moveItem(at: url(from), to: url(to))
  }

  func delete(path: String, expected: Data?) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      writingItemAt: try url(path), options: .forDeleting,
      error: &coordination
    ) { item in
      result = Result {
        if let expected {
          guard try Data(contentsOf: item) == expected else { throw VaultError.Conflict }
          guard unlink(item.path) == 0 else { throw VaultError.Unavailable }
        } else if rmdir(item.path) != 0 {
          throw VaultError.Conflict
        }
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }
}
