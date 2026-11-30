import SwiftUI

enum Route { case replace, follow, back, forward }

@Observable @MainActor
final class AppModel {
  var service: VaultService?
  var vaultName = ""
  var currentVaultID: String?
  var recent: [SavedVault] = []
  var picker = false
  var errorMessage: String?
  var nodes: [TreeNode] = []
  var expanded: Set<String> = []
  var path: String?
  var documentKind: NodeKind = .note
  var source = ""
  var blocks: [Block] = []
  var back: [String] = []
  var forward: [String] = []
  var writable = false
  var drawer = false
  var docked = true
  var searching = false
  var editing = false
  var caret = 0
  var readerOffset: CGFloat = 0
  var loading = false
  var catalogRevision = 0
  private var dirty = false
  private var autosave: Task<Void, Never>?
  private var activeSave: Task<Bool, Never>?
  private var didRestore = false
  private var treeKey: String { "expanded:" + (currentVaultID ?? "") }

  var title: String { path.map { Self.title($0) } ?? vaultName }

  static func title(_ path: String) -> String {
    let url = URL(fileURLWithPath: path)
    return url.pathExtension.lowercased() == "md"
      ? url.deletingPathExtension().lastPathComponent : url.lastPathComponent
  }

  func restore() async {
    guard !didRestore else { return }
    didRestore = true
    if let data = UserDefaults.standard.data(forKey: "recentVaults") {
      recent = (try? JSONDecoder().decode([SavedVault].self, from: data)) ?? []
    }
    #if DEBUG
      let args = ProcessInfo.processInfo.arguments
      if let i = args.firstIndex(of: "-DatalithVault"), args.indices.contains(i + 1) {
        await open(URL(fileURLWithPath: args[i + 1]))
        return
      }
    #endif
    if let first = recent.first { await reopen(first) }
  }

  func reopen(_ saved: SavedVault) async {
    do { await open(try saved.resolve(), savedID: saved.id) } catch {
      errorMessage = error.localizedDescription
    }
  }

  func open(_ url: URL, savedID: String? = nil) async {
    guard !loading, service?.url.standardizedFileURL != url.standardizedFileURL else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    let next = VaultService(url: url)
    do {
      let events = CatalogEvents { [weak self, weak next] paths, structure in
        Task { @MainActor in
          guard let self, let next, self.service === next else { return }
          await self.changed(paths, structure: structure, session: next)
        }
      }
      let (name, writable, nodes) = try await next.open(events: events)
      // Bookmarks follow a moved folder, including its new container after an app update.
      let matching = recent.filter {
        (try? $0.resolve().standardizedFileURL) == url.standardizedFileURL
      }
      let saved = try await next.bookmark(id: savedID ?? matching.first?.id ?? UUID().uuidString)
      service = next
      currentVaultID = saved.id
      let previousIDs = Set(matching.map(\.id))
      recent.removeAll { $0.id == saved.id || previousIDs.contains($0.id) }
      recent.insert(saved, at: 0)
      UserDefaults.standard.set(try JSONEncoder().encode(recent), forKey: "recentVaults")
      vaultName = name
      self.writable = writable
      self.nodes = nodes
      expanded = Set(UserDefaults.standard.stringArray(forKey: treeKey) ?? [])
      path = nil
      source = ""
      dirty = false
      blocks = []
      back = []
      forward = []
      editing = false
      searching = false
      drawer = true
      docked = true
    } catch { errorMessage = error.localizedDescription }
  }

  func changed(_ paths: [String], structure: Bool, session: VaultService) async {
    catalogRevision += 1
    do {
      if structure {
        let tree = try await session.tree()
        if service === session { nodes = tree }
      }
      guard service === session, !loading, !dirty, documentKind == .note,
        let file = path, paths.contains(file)
      else { return }
      let original = source
      let (text, rendered) = try await session.read(file)
      guard service === session, file == path, !dirty, !loading, original == source else { return }
      if text != source {
        source = text
        blocks = rendered
      }
    } catch { if service === session { errorMessage = error.localizedDescription } }
  }

  func toggleFolder(_ path: String) {
    if expanded.contains(path) { expanded.remove(path) } else { expanded.insert(path) }
    rememberExpansion()
  }

  private func rememberExpansion() {
    UserDefaults.standard.set(Array(expanded), forKey: treeKey)
  }

  private func kind(of file: String, in nodes: [TreeNode]) -> NodeKind? {
    for node in nodes {
      if node.path == file { return node.kind }
      if node.kind == .folder, file.hasPrefix(node.path + "/") {
        return kind(of: file, in: node.children)
      }
    }
    return nil
  }

  func navigate(_ file: String, via route: Route) async {
    guard !loading, let service else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    do {
      let kind = kind(of: file, in: nodes) ?? .other
      let (text, rendered) = kind == .note ? try await service.read(file) : ("", [])
      await service.observe(kind == .note ? file : nil)
      switch route {
      case .replace:
        back = []
        forward = []
      case .follow:
        if let path, path != file { back.append(path) }
        forward = []
      case .back:
        _ = back.popLast()
        if let path { forward.append(path) }
      case .forward:
        _ = forward.popLast()
        if let path { back.append(path) }
      }
      path = file
      documentKind = kind
      source = text
      blocks = rendered
      readerOffset = 0
      caret = 0
      dirty = false
      editing = false
      searching = false
      drawer = false
      var parts = file.split(separator: "/").dropLast()
      while !parts.isEmpty {
        expanded.insert(parts.joined(separator: "/"))
        parts = parts.dropLast()
      }
      rememberExpansion()
    } catch { errorMessage = error.localizedDescription }
  }

  func follow(_ authored: String) async {
    let target = authored.removingPercentEncoding ?? authored
    guard let session = service, let destination = await session.resolve(target),
      session === service
    else { return }
    await navigate(destination, via: .follow)
  }

  func beginEditing(at offset: Int) {
    guard writable, !loading else { return }
    caret = min(max(0, offset), source.utf16.count)
    editing = true
  }

  func edited(_ text: String) {
    source = text
    dirty = true
    autosave?.cancel()
    autosave = Task {
      try? await Task.sleep(for: .milliseconds(500))
      guard !Task.isCancelled else { return }
      _ = await flush()
    }
  }

  @discardableResult
  func flush() async -> Bool {
    if let activeSave { return await activeSave.value }
    guard dirty, let service, let file = path else { return true }
    let job = Task {
      defer { activeSave = nil }
      return await saveChanges(to: file, session: service)
    }
    activeSave = job
    return await job.value
  }

  private func saveChanges(to file: String, session service: VaultService) async -> Bool {
    do {
      while dirty, self.service === service, path == file {
        let snapshot = source
        try await service.write(snapshot, to: file)
        if self.service === service, path == file, source == snapshot { dirty = false }
      }
      return true
    } catch {
      errorMessage = error.localizedDescription
      return false
    }
  }

  func done() async {
    guard !loading, let service else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    blocks = await service.render(source)
    editing = false
  }

  func showSearch() {
    guard service != nil, !editing else { return }
    drawer = false
    searching = true
  }
}
