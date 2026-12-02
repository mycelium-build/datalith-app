import SwiftUI

enum Route { case replace, deepLink, follow, back, forward }

@Observable @MainActor
final class AppModel {
  var service: VaultService?
  var vaultName = ""
  var currentVaultID: String?
  var recent: [SavedVault] = []
  var paneSharedFile: SharedFile?
  var browserSheet: BrowserSheet?
  var browserPicker = false
  var replacingRecentID: String?
  var toast: VaultToast?
  var picker = false
  var nodes: [TreeNode] = [] {
    didSet {
      var files: [String: TreeNode] = [:]
      var counts: [String: Int] = [:]
      func visit(_ nodes: [TreeNode]) {
        for node in nodes {
          if node.kind == .folder {
            visit(node.children)
          } else {
            files[node.path] = node
            counts[node.name.lowercased(), default: 0] += 1
          }
        }
      }
      visit(nodes)
      filesByPath = files
      ambiguousNames = Set(counts.compactMap { $0.value > 1 ? $0.key : nil })
    }
  }
  private(set) var filesByPath: [String: TreeNode] = [:]
  private(set) var ambiguousNames: Set<String> = []
  private(set) var recentFiles: [String] = []
  private var recentFilesKey: String { "recentFiles:" + (currentVaultID ?? "") }

  private func saveRecentFiles(_ paths: [String]) {
    recentFiles = Array(paths.prefix(20))
    UserDefaults.standard.set(recentFiles, forKey: recentFilesKey)
  }
  var expanded: Set<String> = []
  var path: String?
  var documentKind: NodeKind = .note
  var base = BasePresentation()
  var definitionWritable = false
  private var baseViews: [String: String] = [:]
  var todo = TodoPresentation()
  var todoWritable = false
  var hasText = false
  var safariURL: URL?
  var source = ""
  var blocks: [Block] = []
  var back: [String] = []
  var forward: [String] = []
  var writable = false
  @ObservationIgnored var rowTouchMoved = false
  var drawer = false
  var docked = true
  var settings = false
  var searching = false
  var editing = false
  var focusEditorOnOpen = true
  var caret = 0
  var editorAnchorY: CGFloat?
  @ObservationIgnored var readerOffset: CGFloat?
  var loading = false {
    didSet { if !loading { dispatchPendingLinks() } }
  }
  private var pendingLinks: [DeepLink] = []
  private var handlingLinks = false
  private var restored = false
  var catalogRevision = 0
  private var dirty = false
  private var autosave: Task<Void, Never>?
  private var activeSave: Task<Bool, Never>?
  private var didRestore = false
  private var treeKey: String { "expanded:" + (currentVaultID ?? "") }

  var title: String {
    if documentKind == .image { return path?.filename ?? "" }
    return path.map { URL(fileURLWithPath: $0).deletingPathExtension().lastPathComponent } ?? ""
  }

  func restore() async {
    guard !didRestore else { return }
    didRestore = true
    defer {
      restored = true
      dispatchPendingLinks()
    }
    if let data = UserDefaults.standard.data(forKey: "recentVaults") {
      recent = (try? JSONDecoder().decode([SavedVault].self, from: data)) ?? []
    }
    #if DEBUG
      let args = ProcessInfo.processInfo.arguments
      if let i = args.firstIndex(of: "-DatalithVault"), args.indices.contains(i + 1) {
        let url = URL(fileURLWithPath: args[i + 1])
        if let j = args.firstIndex(of: "-DatalithDocument"), args.indices.contains(j + 1) {
          await open(url, remember: false)
          if service != nil { await navigate(args[j + 1], via: .replace) }
        } else {
          await open(url)
        }
        return
      }
    #endif
    if UserDefaults.standard.bool(forKey: "documentationSelected") || recent.isEmpty {
      await open(VaultService.documentation)
    } else if let first = recent.first {
      await reopen(first)
    }
  }

  func receive(_ url: URL) {
    guard let link = parseDeepLink(url: url.absoluteString), case .open = link else { return }
    pendingLinks.append(link)
    dispatchPendingLinks()
  }

  private func dispatchPendingLinks() {
    guard restored, !loading, !handlingLinks, !pendingLinks.isEmpty else { return }
    handlingLinks = true
    Task {
      defer { handlingLinks = false }
      while !loading, !pendingLinks.isEmpty {
        if case .open(let vault, let path) = pendingLinks.removeFirst() {
          await openLink(vault: vault, path: path)
        }
      }
    }
  }

  private func openLink(vault: String, path: String) async {
    // Desktop settings::known_vault_paths considers the active disk vault first,
    // followed by reachable recents. Embedded documentation is excluded.
    var known = recent.compactMap(\.availableURL)
    if let current = service?.url, current != VaultService.documentation,
      (try? current.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
      known.insert(current, at: 0)
    }
    guard let target = resolveLinkVault(id: vault, paths: known.map(\.path)),
      let url = known.first(where: { $0.path == target })
    else { showToast("Vault not found: " + vault); return }
    guard let key = relativeLinkPath(path: path) else { showToast("File not found: " + path); return }
    settings = false
    browserSheet = nil
    picker = false
    safariURL = nil
    if service?.url != url { await open(url) }
    guard service?.url == url else { return }
    await navigate(key, via: .deepLink)
  }

  func refreshOnForeground() async {
    guard let session = service, session.url != VaultService.documentation else { return }
    do {
      let tree = try await session.refreshNewNotes(known: Set(nodes.map(\.path)))
      if service === session { nodes = tree }
    } catch { if service === session { showToast(fileMessage(error)) } }
  }

  func reopen(_ saved: SavedVault) async {
    do {
      let url = try saved.resolve()
      guard saved.available else { throw CocoaError(.fileNoSuchFile) }
      await open(url, savedID: saved.id)
    } catch {
      if service == nil { await open(VaultService.documentation) }
      chooseFolder(replacing: saved.id)
    }
  }

  func open(_ url: URL, savedID: String? = nil, remember: Bool = true) async {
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
      if url == VaultService.documentation {
        currentVaultID = "documentation"
      } else if !remember {
        currentVaultID = "debug:" + url.standardizedFileURL.path
      } else {
        let saved = try await next.bookmark(id: savedID ?? matching.first?.id ?? UUID().uuidString)
        let previousIDs = Set(matching.map(\.id))
        recent = [saved] + recent.filter { $0.id != saved.id && !previousIDs.contains($0.id) }
        currentVaultID = saved.id
      }
      baseViews.removeAll()
      service = next
      toast = nil
      if remember {
        saveRecents()
        UserDefaults.standard.set(
          url == VaultService.documentation, forKey: "documentationSelected")
      }
      vaultName = name
      self.writable = writable
      self.nodes = nodes
      recentFiles = UserDefaults.standard.stringArray(forKey: recentFilesKey) ?? []
      expanded = Set(UserDefaults.standard.stringArray(forKey: treeKey) ?? [])
      path = nil
      source = ""
      hasText = false
      dirty = false
      blocks = []
      back = []
      forward = []
      editing = false
      searching = false
      drawer = true
      docked = true
    } catch { showToast(fileMessage(error)) }
  }

  func chooseFolder(replacing id: String? = nil) {
    replacingRecentID = id
    if browserSheet == nil {
      picker = true
    } else {
      browserPicker = true
    }
  }

  private func saveRecents() {
    UserDefaults.standard.set(try? JSONEncoder().encode(recent), forKey: "recentVaults")
    SharedVaults(recent: recent, current: currentVaultID).publish()
  }

  func removeRecent(_ saved: SavedVault) async {
    if currentVaultID == saved.id {
      if let next = recent.first(where: { $0.id != saved.id && $0.available }) {
        await reopen(next)
      } else {
        await open(VaultService.documentation)
      }
      guard currentVaultID != saved.id else { return }
    }
    UserDefaults.standard.removeObject(forKey: "recentFiles:" + saved.id)
    recent.removeAll { $0.id == saved.id }
    saveRecents()
  }

  func changed(_ paths: [String], structure: Bool, session: VaultService) async {
    catalogRevision += 1
    do {
      if structure {
        let tree = try await session.tree()
        if service === session { nodes = tree }
      }
      guard service === session, !loading, !dirty, hasText,
        let file = path, paths.contains(file)
      else { return }
      let original = source
      let (text, rendered) = try await session.read(file, markdown: documentKind == .note)
      guard service === session, file == path, !dirty, !loading, original == source else { return }
      if let text, text != source {
        source = text
        blocks = rendered
      }
    } catch { if service === session { showToast(fileMessage(error)) } }
  }

  func toggleFolder(_ path: String) {
    if expanded.contains(path) { expanded.remove(path) } else { expanded.insert(path) }
    rememberExpansion()
  }

  private func rememberExpansion() {
    UserDefaults.standard.set(Array(expanded), forKey: treeKey)
  }

  func navigate(_ file: String, via route: Route) async {
    guard !loading, let service else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    if route == .replace, file == path {
      back = []
      forward = []
      searching = false
      drawer = false
      return
    }
    do {
      let kind: NodeKind
      if route != .deepLink, let listed = filesByPath[file] { kind = listed.kind }
      else {
        do { kind = try await service.fileKind(file) }
        catch { showToast("File not found: " + file); return }
      }
      let (text, rendered): (String?, [Block]) =
        kind == .image
        ? (nil, []) : try await service.read(file, markdown: kind == .note)
      await service.observe(text == nil ? nil : file)
      switch route {
      case .replace, .deepLink:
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
      saveRecentFiles([file] + recentFiles.filter { $0 != file && filesByPath[$0] != nil })
      if documentKind == .base, let path { baseViews[path] = base.selected }
      base = BasePresentation()
      base.selected = baseViews[file]
      definitionWritable = kind == .base && writable && FileManager.default.isWritableFile(
        atPath: service.url.appendingPathComponent(file).path)
      path = file
      documentKind = kind
      todo = TodoPresentation(key: (currentVaultID ?? "") + "/" + file)
      todoWritable = kind == .todo && writable && FileManager.default.isWritableFile(
        atPath: service.url.appendingPathComponent(file).path)
      hasText = text != nil
      source = text ?? ""
      blocks = rendered
      readerOffset = nil
      caret = 0
      dirty = false
      editing =
        hasText && writable && kind != .todo && kind != .base
        && (kind != .note || DocumentOpenMode.current == .editing)
      focusEditorOnOpen = !searching
      editorAnchorY = nil
      searching = false
      drawer = false
      revealParent(of: file)
    } catch { showToast(fileMessage(error)) }
  }

  func revealParent(of file: String) {
    var parts = file.split(separator: "/").dropLast()
    while !parts.isEmpty {
      expanded.insert(parts.joined(separator: "/"))
      parts = parts.dropLast()
    }
    rememberExpansion()
  }

  func follow(_ authored: String) async {
    let target = authored.removingPercentEncoding ?? authored
    guard let session = service, let file = path else { return }
    let destination = await session.resolve(target, from: file)
    guard session === service, path == file else { return }
    if let destination {
      await navigate(destination, via: .follow)
    } else {
      showToast("Link target not found: " + target)
    }
  }

  func beginEditing(at offset: Int, viewportY: CGFloat? = nil) {
    guard writable, hasText, documentKind != .todo, !loading else { return }
    guard documentKind != .base || (definitionWritable && base.cell == nil) else { return }
    focusEditorOnOpen = true
    editorAnchorY = viewportY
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
    if base.cell != nil {
      await base.commit(model: self)
      guard base.cell == nil else { return false }
    }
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
      showToast(fileMessage(error))
      return false
    }
  }

  func done() async {
    guard !loading, let service else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    blocks = documentKind == .note ? await service.render(source) : []
    editing = false
  }

  func remapPaths(from old: String, to new: String) {
    func remap(_ key: String) -> String {
      key == old || key.hasPrefix(old + "/") ? new + String(key.dropFirst(old.count)) : key
    }
    saveRecentFiles(recentFiles.map(remap))
    back = back.map(remap)
    forward = forward.map(remap)
    expanded = Set(expanded.map(remap))
    path = path.map(remap)
  }

  func perform(_ action: FileAction) async throws {
    guard writable, !loading, let service else { throw CocoaError(.userCancelled) }
    loading = true
    defer { loading = false }
    guard await flush() else { throw CocoaError(.fileWriteUnknown) }
    let result = try await service.perform(action)
    nodes = try await service.tree()
    switch result {
    case .created(let file, let kind):
      revealParent(of: file)
      if kind != .folder {
        loading = false
        await navigate(file, via: .replace)
        if path == file && kind == .note { beginEditing(at: 0) }
      }
    case .relocated(let old, let new):
      remapPaths(from: old, to: new)
      revealParent(of: new)
      if let updated = path, hasText {
        await service.observe(updated)
        let document = try await service.read(updated, markdown: documentKind == .note)
        source = document.0 ?? ""
        hasText = document.0 != nil
        blocks = document.1
      }
    case .duplicated: break
    case .deleted(let key, let item):
      func removed(_ file: String) -> Bool { file == key || file.hasPrefix(key + "/") }
      let reopen = path.flatMap { removed($0) ? $0 : nil }
      saveRecentFiles(recentFiles.filter { !removed($0) })
      back.removeAll(where: removed)
      forward.removeAll(where: removed)
      if reopen != nil {
        await service.observe(nil)
        path = nil
        editing = false
        source = ""
        blocks = []
      }
      showToast("“" + key.filename + "” deleted") { [weak self] in
        Task {
          do { try await self?.perform(.restore(item, reopen)) }
          catch { self?.showToast(fileMessage(error)) }
        }
      }
    case .restored(let file):
      if let file {
        loading = false
        await navigate(file, via: .replace)
      }
    }
  }

  func showToast(_ message: String, undo: (() -> Void)? = nil) {
    let next = VaultToast(message: message, undo: undo)
    toast = next
    UIAccessibility.post(
      notification: .announcement, argument: message + (undo == nil ? "" : ". Undo"))
    Task {
      try? await Task.sleep(for: .seconds(undo == nil ? 2 : 5))
      if toast?.id == next.id { toast = nil }
    }
  }

  func showSearch() {
    guard service != nil, !editing else { return }
    drawer = false
    searching = true
  }
}
