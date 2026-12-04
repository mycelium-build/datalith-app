import SwiftUI

/// The state of the screens not moved to the core yet. The vault, the tree, the drawer, search,
/// the file sheets and what the content shows are the core's (`ShellView`, `SidebarView`,
/// `DocumentView`): `service` wraps the session the core opened, by its `vault_session`, and these
/// screens follow the core's visit: a Base's graph until S7, the image viewer until S9.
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
  /// The core's visit these screens are set up for, and the core's view still to set them up for.
  @ObservationIgnored private var shown: UInt64?
  @ObservationIgnored private var latest: DocumentView?
  @ObservationIgnored private var syncing = false
  /// Where the visit shown was last left on screen (this shell's encoding): a reader shown again
  /// after editing starts there.
  @ObservationIgnored private var left: (visit: UInt64, position: ViewPosition)?
  /// The core's visit these screens show (`DocumentView.visit`), and its file.
  private(set) var visit: UInt64 = 0
  var path: String?
  var documentKind: NodeKind = .note
  /// A Base's graph view, drawn by the old graph screen until S7.
  var graph = GraphPresentation()
  /// ⌘F and ⌘N on the core's todo list, and whether one of its fields is typed in.
  let todoFocus = TodoFocus()
  var safariURL: URL?
  @ObservationIgnored var rowTouchMoved = false
  var settings = false
  /// A note or a Base's definition in editing (the core's).
  var editing: Bool {
    switch core.store.document.body {
    case .noteEditing, .baseDefinition: true
    default: false
    }
  }
  var focusEditorOnOpen = true
  /// Where on screen the double tap that opened the note editor landed.
  var editorAnchorY: CGFloat?
  var loading = false {
    didSet { if !loading { dispatchPendingLinks() } }
  }
  private var pendingLinks: [DeepLink] = []
  private var handlingLinks = false
  private var restored = false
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

  /// Starts the core once, then applies the debug launch arguments.
  func restore() async {
    guard !didRestore else { return }
    didRestore = true
    defer {
      restored = true
      dispatchPendingLinks()
    }
    #if DEBUG
      // An upgrade from a build before the core: no prefs.json yet, so the migration runs.
      if ProcessInfo.processInfo.arguments.contains("-freshPrefs") {
        try? FileManager.default.removeItem(
          at: SharedVaults.dataDirectory.appendingPathComponent("prefs.json"))
      }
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
      let recentFiles = defaults.stringArray(forKey: "recentFiles:" + id) ?? []
      return LegacyVaultMemory(
        grant: grant, expanded: defaults.stringArray(forKey: "expanded:" + id) ?? [],
        current: recentFiles.first, recentFiles: recentFiles)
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

  /// The grant and name the builds before the core kept for the folder at `url` (the old
  /// `recentVaults` key): the migration handed that vault's memory, its recent files included, to
  /// the core under this grant.
  static func legacyGrant(of url: URL) -> (grant: String, name: String)? {
    struct Saved: Decodable {
      let name: String
      let bookmark: Data
    }
    guard let data = UserDefaults.standard.data(forKey: "recentVaults"),
      let saved = try? JSONDecoder().decode([Saved].self, from: data)
    else { return nil }
    let folder = url.standardizedFileURL.resolvingSymlinksInPath()
    return saved.lazy.map { ($0.bookmark.base64EncodedString(), $0.name) }.first {
      IosPlatform.folder(of: $0.0)?.standardizedFileURL.resolvingSymlinksInPath() == folder
    }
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
      let legacy = known == nil ? Self.legacyGrant(of: url) : nil
      let grant = try known?.id ?? legacy?.grant ?? IosPlatform.grant(for: url)
      core.dispatch(
        .vaultPicked(grant: grant, name: known?.name ?? legacy?.name ?? url.lastPathComponent))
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
      if shown != view.visit {
        await show(view)
      } else if let file = view.path, file != path {
        // Renamed or moved while shown: the same visit.
        path = file
      }
      // The editor keeps the tapped line where it was only when a tap placed its caret.
      if case .noteEditing(let start) = view.body, start.caret == nil { editorAnchorY = nil }
      shown = view.visit
    }
  }

  /// Binds these screens to the core's session `generation` (none: no vault is open), with the
  /// old namespace's `Vault` over the core's catalog. Never opens a vault itself.
  private func bind(_ generation: UInt64?) async {
    guard generation == session else { return }
    let next = generation.flatMap { core.legacyVault($0) }.map { VaultService(vault: $0) }
    service = next
    bound = next == nil ? nil : generation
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
    await sync()
    if let pending,
      pending.folder.standardizedFileURL.resolvingSymlinksInPath()
        == next.url.standardizedFileURL.resolvingSymlinksInPath()
    {
      self.pending = nil
      core.dispatch(.fileOpened(path: pending.path))
    }
  }

  /// Nothing shown.
  private func clear() {
    path = nil
    graph = GraphPresentation()
  }

  /// A new visit.
  private func show(_ view: DocumentView) async {
    clear()
    left = nil
    visit = view.visit
    guard service != nil else { return }
    let file = view.path
    let kind: NodeKind
    switch view.body {
    case .todo: kind = .todo
    case .base, .baseDefinition: kind = .base
    case .image: kind = .image
    case .empty, .loading, .noteReading, .noteEditing, .unavailable: kind = .note
    }
    documentKind = kind
    path = file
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

  /// A graph node: the core opens it as a followed link.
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

  /// ✓ and Read: a note or a Base's definition goes back through the core, which saves it.
  func done() async {
    if editing { core.dispatch(.editorKeyboardDone) }
  }

  /// The core renamed or moved `from` to `to`, or deleted it (`to` nil): the file
  /// these screens show follows it, what was under a folder with it. Comes before the update that
  /// shows the change.
  func pathChanged(from: String, to: String?) {
    guard let to else { return }
    func remap(_ key: String) -> String {
      key == from || key.hasPrefix(from + "/") ? to + String(key.dropFirst(from.count)) : key
    }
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
      guard let service, let file else { return }
      do {
        let shared = try await service.shareFile(file)
        guard self.service === service else { return }
        if coreSheet || sheetShown { shareAfterSheet = shared } else { paneSharedFile = shared }
      } catch { showToast(fileMessage(error)) }
    }
  }

  /// The core wants the note editor focused (the keyboard up when `keyboard`).
  func focusEditor(keyboard: Bool) {
    guard keyboard else { return }
    focusEditorOnOpen = true
    core.editor?.view?.becomeFirstResponder()
  }

  func openInApp(_ url: URL) { safariURL = url }
}
