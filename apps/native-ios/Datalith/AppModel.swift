import SwiftUI

/// The state of the screens not moved to the core yet. The vault, the tree, the drawer, search,
/// the file sheets and what the content shows are the core's (`ShellView`, `SidebarView`,
/// `DocumentView`): `service` wraps the session the core opened, by its `vault_session`, and these
/// screens follow the core's visit: the editor until S3, todo lists until S5, Bases until S6, the
/// image viewer until S9.
@Observable @MainActor
final class AppModel: EffectPresenter {
  var service: VaultService?
  /// The open vault's key for the per-vault memory of these screens: its grant, or the
  /// documentation's.
  private(set) var currentVaultID: String?
  var paneSharedFile: SharedFile?
  /// The folder picker (Effect.pickFolder); it waits for the core's sheet to go first.
  var picker = false
  @ObservationIgnored var pickAfterSheet = false
  /// A file to share (Effect.share) once the core's sheet it was pressed in has gone.
  @ObservationIgnored var shareAfterSheet: SharedFile?
  @ObservationIgnored private var session: UInt64?
  /// The session `service` wraps: a write of these screens checks it where it writes.
  @ObservationIgnored private(set) var bound: UInt64?
  /// A file to open once the core has opened the vault at this folder (a debug launch argument).
  @ObservationIgnored private var pending: (folder: URL, path: String)?
  /// The core's visit and editor generation these screens are set up for, and the core's view
  /// still to set them up for.
  @ObservationIgnored private var shown: (visit: UInt64, generation: UInt64?)?
  @ObservationIgnored private var latest: DocumentView?
  @ObservationIgnored private var syncing = false
  /// Where the visit shown was last left on screen (this shell's encoding): a reader shown again
  /// after editing starts there.
  @ObservationIgnored private var left: (visit: UInt64, position: ViewPosition)?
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
  /// The core's visit these screens show (`DocumentView.visit`), and its file.
  private(set) var visit: UInt64 = 0
  var path: String?
  var documentKind: NodeKind = .note
  var base = BasePresentation()
  var definitionWritable = false
  private var baseViews: [String: String] = [:]
  var todo = TodoPresentation()
  var todoWritable = false
  /// `source` holds the file's text: a note in editing, a todo list, a Base's definition.
  var hasText = false
  var safariURL: URL?
  var source = ""
  @ObservationIgnored var rowTouchMoved = false
  var settings = false
  /// The note's editing the core started (`EditorStart.generation`): the old editor shows it and
  /// saves it until S3.
  private(set) var generation: UInt64?
  /// A Base's definition in the old editor, until S6.
  var editingDefinition = false
  var editing: Bool { generation != nil || editingDefinition }
  var focusEditorOnOpen = true
  var caret = 0
  var editorAnchorY: CGFloat?
  /// The old editor's keyboard bar and keyboard, until S3.
  let editorControls = EditorControls()
  var loading = false {
    didSet { if !loading { dispatchPendingLinks() } }
  }
  private var pendingLinks: [DeepLink] = []
  private var handlingLinks = false
  private var restored = false
  var catalogRevision = 0
  /// Text not saved yet: the core knows, so leaving the document or the vault waits for a save
  /// (Effect.flushDocument).
  private var dirty = false {
    didSet { if dirty != oldValue { core.dispatch(.documentUnsaved(unsaved: dirty)) } }
  }
  /// The text last written of the note in editing.
  @ObservationIgnored private var saved = ""
  private var autosave: Task<Void, Never>?
  private var activeSave: Task<Bool, Never>?
  private var didRestore = false

  private var core: Core { Core.shared }
  var writable: Bool { service != nil && core.store.sidebar.readOnly == nil }
  /// The core's drawer: opening asks the core, which refuses when its gate is shut.
  var drawer: Bool {
    get { core.store.shell.drawerOpen }
    set { core.dispatch(.drawerSettled(open: newValue)) }
  }
  /// The core's search panel.
  var searching: Bool {
    get { core.store.shell.searchOpen }
    set { core.dispatch(.searchSettled(open: newValue)) }
  }
  /// The core's sheet is up.
  var coreSheet: Bool { core.store.shell.sheet != nil }
  /// Wide layouts: the sidebar is docked unless the content bar's toggle hid it.
  var docked: Bool { !core.store.shell.sidebarHidden }

  /// The debug launch argument naming a folder to open (reviewers, UI tests).
  private static let vaultArgument = "-DatalithVault"

  /// The parity walk's test drives this run (debug builds): the core's state, layout included, is
  /// the walk step's.
  static let walking: Bool = {
    #if DEBUG
      ProcessInfo.processInfo.arguments.contains("-parityWalkStep")
    #else
      false
    #endif
  }()

  /// How long each write of a document waits once its text is taken, in milliseconds (debug
  /// builds, `-slowWrites`): a UI test edits while a write is under way.
  static let slowWrites: Int? = {
    #if DEBUG
      let args = ProcessInfo.processInfo.arguments
      if let i = args.firstIndex(of: "-slowWrites"), args.indices.contains(i + 1) {
        return Int(args[i + 1])
      }
    #endif
    return nil
  }()

  /// Starts the core once, then applies the debug launch arguments.
  func restore() async {
    guard !didRestore else { return }
    didRestore = true
    defer {
      restored = true
      dispatchPendingLinks()
    }
    #if DEBUG
      // A debug launch names its vault: the core must not first reopen the last one (which a
      // previous test run may have deleted), as the app before the core did not.
      if ProcessInfo.processInfo.arguments.contains(Self.vaultArgument) {
        let file = SharedVaults.dataDirectory.appendingPathComponent("prefs.json")
        if let data = try? Data(contentsOf: file),
          var prefs = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
          prefs["open_vault"] = nil
          try? JSONSerialization.data(withJSONObject: prefs).write(to: file, options: .atomic)
        }
      }
    #endif
    core.start(legacy: Self.legacyPrefs())
    // The core takes a vault (a link's, a debug launch's) once it has read its preferences.
    for _ in 0..<100 where core.store.shell.loading {
      try? await Task.sleep(for: .milliseconds(50))
    }
    // "Open notes in" is the core's setting; the old Settings screen still keeps it until S8, so
    // its value is handed over once the core's preferences are read, and on every change there.
    if !Self.walking { openModeChanged(DocumentOpenMode.current) }
    #if DEBUG
      let args = ProcessInfo.processInfo.arguments
      if let i = args.firstIndex(of: Self.vaultArgument), args.indices.contains(i + 1) {
        let url = URL(fileURLWithPath: args[i + 1])
        if let j = args.firstIndex(of: "-DatalithDocument"), args.indices.contains(j + 1) {
          pending = (url, args[j + 1])
        }
        picked(url)
      }
      if let i = args.firstIndex(of: "-parityWalkStep"), args.indices.contains(i + 1) {
        core.dispatch(.parityShow(step: args[i + 1]))
      }
    #endif
  }

  /// The preferences of the builds before the core, handed over once (architecture §9.3): the
  /// recent vaults with their bookmarks, the open vault, and per vault its expanded folders and
  /// last file. The old keys are left as they are.
  static func legacyPrefs() -> LegacyPrefs {
    struct Saved: Decodable {
      let id: String
      let name: String
      let bookmark: Data
    }
    let defaults = UserDefaults.standard
    let saved = defaults.data(forKey: "recentVaults")
      .flatMap { try? JSONDecoder().decode([Saved].self, from: $0) } ?? []
    let documentation = defaults.bool(forKey: "documentationSelected")
    let recents = saved.map { LegacyRecent(grant: $0.bookmark.base64EncodedString(), name: $0.name) }
    func memory(_ id: String, grant: String?) -> LegacyVaultMemory {
      LegacyVaultMemory(
        grant: grant, expanded: defaults.stringArray(forKey: "expanded:" + id) ?? [],
        current: defaults.stringArray(forKey: "recentFiles:" + id)?.first)
    }
    // The old app opened the documentation when it had no recent vault.
    let used = defaults.object(forKey: "recentVaults") != nil
    return LegacyPrefs(
      recentVaults: recents,
      openGrant: documentation ? nil : recents.first?.grant,
      openDocumentation: documentation || (used && recents.isEmpty),
      vaults: [memory("documentation", grant: nil)]
        + zip(saved, recents).map { memory($0.id, grant: $1.grant) })
  }

  /// The open vault's recent files (Search's recents), most recent first, under its key (its
  /// folder). The builds before the core kept them under the vault's old id
  /// (`recentFiles:<UUID>`): the first time a vault opens here, its whole list is copied to its
  /// key, in order. The old key stays, for a rollback.
  private func loadRecentFiles(of vault: VaultService) -> [String] {
    let defaults = UserDefaults.standard
    if let saved = defaults.stringArray(forKey: recentFilesKey) { return saved }
    guard vault.url != VaultService.documentation,
      let id = Self.legacyVaultID(
        of: vault.url, recentVaults: defaults.data(forKey: "recentVaults"),
        live: { core.platform.url(of: $0) != nil }),
      let legacy = defaults.stringArray(forKey: "recentFiles:" + id)
    else { return [] }
    defaults.set(legacy, forKey: recentFilesKey)
    return legacy
  }

  /// The id the builds before the core gave the vault at `url`: the recent vault whose bookmark is
  /// the grant the core holds open (`live`), else whose bookmark resolves to the same folder.
  /// `recentVaults` is the old `recentVaults` key's value.
  static func legacyVaultID(of url: URL, recentVaults: Data?, live: (String) -> Bool) -> String? {
    struct Saved: Decodable {
      let id: String
      let bookmark: Data
    }
    guard let data = recentVaults,
      let saved = try? JSONDecoder().decode([Saved].self, from: data)
    else { return nil }
    if let open = saved.first(where: { live($0.bookmark.base64EncodedString()) }) { return open.id }
    let folder = url.standardizedFileURL.resolvingSymlinksInPath()
    return saved.first {
      IosPlatform.folder(of: $0.bookmark.base64EncodedString())?.standardizedFileURL
        .resolvingSymlinksInPath() == folder
    }?.id
  }

  /// A folder the user picked (or a debug launch named): the core opens it. A folder already
  /// among the recent vaults keeps its grant.
  func picked(_ url: URL) {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let target = url.standardizedFileURL.resolvingSymlinksInPath()
    let known = SharedVaults.load().recent.first {
      (try? $0.resolve().standardizedFileURL.resolvingSymlinksInPath()) == target
    }
    do {
      let grant = try known?.id ?? IosPlatform.grant(for: url)
      core.dispatch(.vaultPicked(grant: grant, name: known?.name ?? url.lastPathComponent))
    } catch {
      showToast(fileMessage(error))
    }
  }

  /// "Open notes in", as the old Settings screen keeps it, handed to the core (until S8).
  func openModeChanged(_ mode: DocumentOpenMode) {
    core.dispatch(.settingSet(id: .generalOpenMode, value: mode.rawValue))
  }

  /// Follows the core's vault session.
  func follow(_ shell: ShellView) {
    guard shell.vaultSession != session else { return }
    session = shell.vaultSession
    let generation = shell.vaultSession
    Task { await bind(generation) }
  }

  /// Follows the core's content: a new visit, or a new editing of the note shown.
  func follow(_ view: DocumentView) {
    latest = view
    Task { await sync() }
  }

  /// Sets these screens up for the core's latest view, in order, once they are bound to the
  /// vault it shows.
  private func sync() async {
    guard !syncing else { return }
    syncing = true
    defer { syncing = false }
    while let view = latest, bound == session {
      latest = nil
      let start: EditorStart? = if case .noteEditing(let start) = view.body { start } else { nil }
      if shown?.visit != view.visit {
        await show(view)
      } else if let file = view.path, file != path {
        // Renamed or moved while shown: the same visit.
        path = file
      }
      edit(start, path: view.path)
      shown = (view.visit, start?.generation)
    }
  }

  /// Binds these screens to the core's session `generation` (none: no vault is open), with the
  /// old namespace's `Vault` over the core's catalog. Never opens a vault itself.
  private func bind(_ generation: UInt64?) async {
    await flush()
    guard generation == session else { return }
    let next = generation.flatMap { core.legacyVault($0) }.map { VaultService(vault: $0) }
    baseViews.removeAll()
    service = next
    bound = next == nil ? nil : generation
    nodes = []
    clear()
    shown = nil
    left = nil
    latest = core.store.document
    guard let next else {
      currentVaultID = nil
      await sync()
      return
    }
    currentVaultID = next.url == VaultService.documentation ? "documentation" : next.url.path
    do {
      let events = CatalogEvents { [weak self, weak next] paths, structure in
        Task { @MainActor in
          guard let self, let next, self.service === next else { return }
          await self.changed(paths, structure: structure, session: next)
        }
      }
      let tree = try await next.subscribe(events: events)
      guard service === next else { return }
      nodes = tree
    } catch { showToast(fileMessage(error)) }
    recentFiles = loadRecentFiles(of: next)
    await sync()
    if let pending,
      pending.folder.standardizedFileURL.resolvingSymlinksInPath()
        == next.url.standardizedFileURL.resolvingSymlinksInPath()
    {
      self.pending = nil
      core.dispatch(.fileOpened(path: pending.path))
    }
  }

  /// Nothing shown: no text, no editor.
  private func clear() {
    path = nil
    source = ""
    saved = ""
    hasText = false
    dirty = false
    generation = nil
    editingDefinition = false
  }

  /// A new visit: a todo list or a Base is read here until its slice, the old editor is dropped.
  private func show(_ view: DocumentView) async {
    await flush()
    if documentKind == .base, let path { baseViews[path] = base.selected }
    clear()
    left = nil
    visit = view.visit
    guard let service else { return }
    let file = view.path
    let kind: NodeKind
    switch view.body {
    case .todo: kind = .todo
    case .base: kind = .base
    case .image: kind = .image
    case .empty, .loading, .noteReading, .noteEditing, .unavailable: kind = .note
    }
    base = BasePresentation()
    base.selected = view.restore.flatMap(Self.baseView) ?? file.flatMap { baseViews[$0] }
    todo = TodoPresentation(key: (currentVaultID ?? "") + "/" + (file ?? ""))
    documentKind = kind
    path = file
    guard let file else { return }
    let writableFile =
      writable && FileManager.default.isWritableFile(atPath: service.url.appendingPathComponent(file).path)
    definitionWritable = kind == .base && writableFile
    todoWritable = kind == .todo && writableFile
    saveRecentFiles([file] + recentFiles.filter { $0 != file && filesByPath[$0] != nil })
    guard kind == .todo || kind == .base else { return }
    do {
      let text = try await service.text(file)
      guard self.service === service, path == file, visit == view.visit else { return }
      source = text ?? ""
      hasText = text != nil
      await service.observe(text == nil ? nil : file)
    } catch { showToast(fileMessage(error)) }
  }

  /// The core's editing of the note shown: a new generation loads its text once, with the caret
  /// where it says and the keyboard up when it asks; leaving editing drops the editor.
  private func edit(_ start: EditorStart?, path file: String?) {
    guard let start, let file else {
      if generation != nil {
        generation = nil
        source = ""
        saved = ""
        hasText = false
        dirty = false
      }
      return
    }
    guard generation != start.generation else { return }
    path = file
    documentKind = .note
    source = start.text
    saved = start.text
    hasText = true
    dirty = false
    caret = min(Int(start.caret ?? 0), start.text.utf16.count)
    focusEditorOnOpen = start.focus
    if start.caret == nil { editorAnchorY = nil }
    generation = start.generation
  }

  /// The Base view a position names (`view <name>`), this shell's encoding.
  private static func baseView(_ position: ViewPosition) -> String? {
    position.encoded.hasPrefix("view ") ? String(position.encoded.dropFirst(5)) : nil
  }

  /// Where the visit shown was last left (a reader shown again after editing), or where the
  /// core restores it.
  func position(of visit: UInt64) -> ViewPosition? {
    if let left, left.visit == visit { return left.position }
    return core.store.document.visit == visit ? core.store.document.restore : nil
  }

  /// Where `visit` is left now: the core keeps it for ← → and the next launch.
  func report(_ visit: UInt64, _ position: ViewPosition) {
    guard visit != 0, visit == core.store.document.visit else { return }
    left = (visit, position)
    do {
      try core.app.setViewport(visit: visit, position: position)
    } catch {}
  }

  /// A Base's view changed: the visit keeps it, for ← → and relaunch.
  func baseViewChanged(_ name: String?) {
    guard let name, documentKind == .base else { return }
    report(visit, ViewPosition(encoded: "view " + name))
  }

  /// A recent file or a search hit (until S4C): the core opens it in a new trail.
  func open(_ file: String) {
    core.dispatch(.fileOpened(path: file))
    if searching { searching = false }
  }

  /// A Base's row, card or graph node: the core opens it as a followed link.
  func openBaseRow(_ file: String) {
    core.dispatch(.baseRowOpened(path: file))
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

  /// An incoming link: this shell only resolves what needs its grants (the folder a link names);
  /// the core opens it, from any screen, and recovers when it can't.
  private func openLink(vault: String, path: String) async {
    // Desktop settings::known_vault_paths considers the active disk vault first,
    // followed by reachable recents.
    let saved = SharedVaults.load().recent
    var known = saved.compactMap(\.availableURL)
    if let current = service?.url, current != VaultService.documentation,
      (try? current.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
      known.insert(current, at: 0)
    }
    guard let key = relativeLinkPath(path: path) else { showToast("File not found: " + path); return }
    settings = false
    picker = false
    safariURL = nil
    let folder = resolveLinkVault(id: vault, paths: known.map(\.path)).flatMap { target in
      saved.first { $0.availableURL?.path == target }
    }
    core.dispatch(
      .openLink(
        vault: folder.map { .folder(grant: $0.id, name: $0.name) } ?? .named(name: vault),
        path: key))
  }

  func changed(_ paths: [String], structure: Bool, session: VaultService) async {
    catalogRevision += 1
    do {
      if structure {
        let tree = try await session.tree()
        if service === session { nodes = tree }
      }
      // A todo list or a Base's definition changed on disk: read again, when nothing is unsaved.
      // A note is the core's.
      guard service === session, !loading, !dirty, hasText, generation == nil,
        documentKind == .todo || documentKind == .base,
        let file = path, paths.contains(file)
      else { return }
      let original = source
      let text = try await session.text(file)
      guard service === session, file == path, !dirty, !loading, original == source else { return }
      if let text, text != source { source = text }
    } catch {
      // A document that went away (deleted, moved): the core drops it as the current file and
      // reports what happened; these screens just follow.
    }
  }

  /// Edits a Base's definition in the old editor (until S6).
  func editDefinition() {
    guard definitionWritable, hasText, documentKind == .base, base.cell == nil, !loading else {
      return
    }
    focusEditorOnOpen = true
    editorAnchorY = nil
    caret = 0
    editingDefinition = true
  }

  func edited(_ text: String) {
    source = text
    dirty = generation != nil ? text != saved : true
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
        #if DEBUG
          // A UI test widens the moment between taking the text and writing it.
          if let delay = Self.slowWrites { try? await Task.sleep(for: .milliseconds(delay)) }
        #endif
        try await service.write(snapshot, to: file)
        if self.service === service, path == file {
          // What the file holds now is what was written. An edit made while it was written
          // (an Undo back to the text saved before) still differs from it: the loop writes again.
          saved = snapshot
          dirty = source != saved
        }
      }
      return true
    } catch {
      showToast(fileMessage(error))
      return false
    }
  }

  /// ✓ and Read: a note goes back to reading through the core (which asks for a save first when
  /// text is unsaved); a Base's definition is saved and read again here.
  func done() async {
    if generation != nil {
      core.dispatch(.editorKeyboardDone)
      return
    }
    guard editingDefinition, !loading else { return }
    loading = true
    defer { loading = false }
    guard await flush() else { return }
    editingDefinition = false
  }

  /// The core renamed or moved `from` to `to`, or deleted it (`to` nil): the recent files follow,
  /// what was under a folder with it. Comes before the update that shows the change.
  func pathChanged(from: String, to: String?) {
    func gone(_ key: String) -> Bool { key == from || key.hasPrefix(from + "/") }
    guard let to else {
      saveRecentFiles(recentFiles.filter { !gone($0) })
      return
    }
    func remap(_ key: String) -> String {
      gone(key) ? to + String(key.dropFirst(from.count)) : key
    }
    saveRecentFiles(recentFiles.map(remap))
    path = path.map(remap)
  }

  /// A toast of these screens, on the core's stack (the legacy bridge, until they move). An undo
  /// acts on the vault it was made in: it names that session.
  func showToast(_ message: String, undo: (() -> Void)? = nil) {
    if let undo {
      core.legacyToast(.info, message, label: Self.undoLabel, session: bound, run: undo)
    } else {
      core.legacyToast(.error, message)
    }
  }

  /// The label of an undoable toast's action: the core's toasts use the same word.
  private static let undoLabel = "Undo"

  /// Sends `action` to the core. Settings are not the core's yet (S8C): its command also opens
  /// the screen these legacy views draw.
  func dispatch(_ action: Action) {
    if case .command(.settingsOpen) = action { settings = true }
    core.dispatch(action)
  }

  func showSearch() {
    guard service != nil, !editing else { return }
    searching = true
  }

  // MARK: EffectPresenter

  func pickFolder() {
    if coreSheet || sheetShown { pickAfterSheet = true } else { picker = true }
  }

  /// The core's sheet is on screen (until its dismissal ends).
  @ObservationIgnored var sheetShown = false

  /// The theme file picker of Settings (S8) is still its own.
  func pickThemeFile() {}

  /// The system share sheet with `file` of the open vault, once its text is saved; after the core's
  /// sheet it was pressed in has gone.
  func share(title: String, text: String, file: String?) {
    Task {
      guard let service, let file, await flush() else { return }
      do {
        let shared = try await service.shareFile(file)
        guard self.service === service else { return }
        if coreSheet || sheetShown { shareAfterSheet = shared } else { paneSharedFile = shared }
      } catch { showToast(fileMessage(error)) }
    }
  }

  /// The user leaves the document or the vault: save, and tell the core whether the text is safe.
  func flushDocument() {
    Task { core.dispatch(.documentFlushed(saved: await flush())) }
  }

  /// The core wants the editor focused (the keyboard up when `keyboard`).
  func focusEditor(keyboard: Bool) {
    guard keyboard else { return }
    focusEditorOnOpen = true
    editorControls.editor?.becomeFirstResponder()
  }

  func openInApp(_ url: URL) { safariURL = url }
}
