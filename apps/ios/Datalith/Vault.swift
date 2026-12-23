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
  var activeID: String? { root?.path }
  var readOnly: Bool { root == nil }
  var files: [String] { entries.filter(\.readable).map(\.path) }

  func close() {
    root?.stopAccessingSecurityScopedResource()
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
    do {
      let parent = url.deletingLastPathComponent()
      let recent = Recent(
        id: url.path, name: url.lastPathComponent,
        location: FileManager.default.displayName(atPath: parent.path),
        bookmark: try url.bookmarkData(options: .minimalBookmark))
      let tree = try scan(url)
      close()
      root = url
      name = recent.name
      entries = tree
      recents = [recent] + recents.filter { $0.id != recent.id }
      drawer = true
    } catch {
      url.stopAccessingSecurityScopedResource()
      self.error = error.localizedDescription
    }
  }

  private func scan(_ url: URL) throws -> [Entry] {
    var documents: [String] = []
    var folders: [String] = []
    func visit(_ dir: URL, prefix: String) throws {
      let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .isRegularFileKey]
      for child in try FileManager.default.contentsOfDirectory(
        at: dir, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles)
      {
        let info = try child.resourceValues(forKeys: keys)
        if info.isSymbolicLink == true { continue }
        let path = prefix + child.lastPathComponent
        if info.isDirectory == true {
          folders.append(path)
          try visit(child, prefix: path + "/")
        } else if info.isRegularFile == true {
          documents.append(path)
        }
      }
    }
    try visit(url, prefix: "")
    return fileTree(files: documents, folders: folders)
  }

  func read(_ entry: Entry) throws -> String {
    if let root { return try String(contentsOf: root.appending(path: entry.path), encoding: .utf8) }
    guard let value = documentationFile(name: entry.path) else {
      throw CocoaError(.fileReadNoSuchFile)
    }
    return value
  }

  func select(_ entry: Entry, travel: Int = 0) {
    do {
      let value = try read(entry)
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
    } catch { self.error = error.localizedDescription }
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
    guard let root, let current else { return false }
    do {
      guard try read(current) == source else {
        failedSave += 1
        error = text(key: .conflict)
        return false
      }
      try value.write(to: root.appending(path: current.path), atomically: true, encoding: .utf8)
      source = value
      return true
    } catch {
      failedSave += 1
      self.error = error.localizedDescription
      return false
    }
  }

  func create(_ kind: TextKey, name: String) {
    guard let root, let child = childName(kind: kind, input: name) else { return }
    do {
      let url = root.appending(component: child)
      if kind == .newFolder {
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
      } else {
        let content = kind == .newBase ? "views:\n  - type: table\n    name: Table\n" : ""
        try Data(content.utf8).write(to: url, options: .withoutOverwriting)
      }
      entries = try scan(root)
      if let entry = entries.first(where: { $0.path == child && $0.readable }) { select(entry) }
    } catch { self.error = error.localizedDescription }
  }
}
