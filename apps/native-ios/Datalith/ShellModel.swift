import SwiftUI

/// What the shell's own chrome keeps besides the core's slices: the presentation (drawer, search,
/// the sheet shown, the pages of Settings), the system pickers and sheets the core's effects ask
/// for, where the visit shown was left on screen, and the debug launch arguments. The vault, the
/// tree, the sheets' content and what the content shows are the core's (`ShellView`,
/// `SidebarView`, `DocumentView`).
@Observable @MainActor
final class ShellModel: EffectPresenter {
  var paneSharedFile: SharedFile?
  /// The folder picker (Effect.pickFolder); it waits for the core's sheet to go first.
  var picker = false
  @ObservationIgnored var pickAfterSheet = false
  /// A file to share (Effect.share) once the core's sheet it was pressed in has gone.
  @ObservationIgnored var shareAfterSheet: SharedFile?
  @ObservationIgnored private var session: UInt64?
  /// A file to open once the core has opened the vault a debug launch argument named.
  @ObservationIgnored private var pending: String?
  /// Where the visit shown was last left on screen (this shell's encoding): a reader shown again
  /// after editing starts there.
  @ObservationIgnored private var left: (visit: UInt64, position: ViewPosition)?
  /// ⌘F and ⌘N on the core's todo list, and whether one of its fields is typed in.
  let todoFocus = TodoFocus()
  var safariURL: URL?
  @ObservationIgnored var rowTouchMoved = false
  /// The theme file picker of Settings is shown (`Effect.pickThemeFile`).
  var themePicking = false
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
  var loading = false
  /// `datalith://` links that came before the core started.
  private var pendingLinks: [URL] = []
  private var restored = false
  private var didRestore = false

  private var core: Core { Core.shared }
  /// A vault is open.
  var hasVault: Bool { core.store.shell.vaultSession != nil }

  // MARK: Presentation (architecture §12.1): the shell's, changed in the gesture's transaction

  // The drawer, search, the sheet, the pages of Settings and the docked sidebar are this shell's:
  // a gesture or a tap changes them at once, in its own animation, and the core hears of it after
  // (its mirror serves its gates, Back and the shortcuts). What the core changes itself (a file
  // opened closes the drawer, a link closes Settings) is adopted when its update arrives.
  private var drawerShown = Presented(false)
  private var searchShown = Presented(false)
  private var sheetShownState = Presented(false)
  private var settingsShown = Presented<[SettingsPageId]>([])
  private var sidebarHiddenShown = Presented(false)

  /// The drawer. Opening it is refused when the core's gate is shut (`ShellView.drawerSwipe`).
  var drawer: Bool {
    get { drawerShown.value }
    set {
      guard newValue != drawerShown.value, !newValue || core.store.shell.drawerSwipe else { return }
      drawerShown.set(newValue)
      core.dispatch(.drawerSettled(open: newValue))
    }
  }
  /// The search panel. Opening it is refused when the core's gate is shut
  /// (`ShellView.searchPull`).
  var searching: Bool {
    get { searchShown.value }
    set {
      guard newValue != searchShown.value, !newValue || core.store.shell.searchPull else { return }
      searchShown.set(newValue)
      core.dispatch(.searchSettled(open: newValue))
    }
  }
  /// The core's sheet is up: its content is the core's, its presentation this shell's. A swipe
  /// down hides it at once and tells the core.
  var coreSheet: Bool {
    get { sheetShownState.value }
    set {
      guard !newValue, sheetShownState.value else { return }
      sheetShownState.set(false)
      core.dispatch(.sheetDismissed)
    }
  }
  /// The last sheet the core gave: still drawn while it slides away.
  @ObservationIgnored private(set) var lastSheet: SheetView?
  var sheet: SheetView? { core.store.shell.sheet ?? lastSheet }
  /// The pages of Settings shown, the root first; empty when Settings is closed.
  var settingsPages: [SettingsPageId] {
    get { settingsShown.value }
    set {
      let old = settingsShown.value
      guard newValue != old else { return }
      settingsShown.set(newValue)
      // The core's stack follows: the pages popped, then those pushed.
      let kept = zip(old, newValue).prefix { $0 == $1 }.count
      for _ in kept..<old.count { core.dispatch(.settingsPopped) }
      for page in newValue[kept...] { core.dispatch(.settingsPagePushed(page: page)) }
    }
  }
  /// Settings are open.
  var settings: Bool { !settingsShown.value.isEmpty }
  /// Wide layouts: the sidebar is docked unless the content bar's toggle hid it.
  var docked: Bool { !sidebarHiddenShown.value }

  /// Follows what the core changed itself in the presentation, animated as the shell's own
  /// changes are; the updates that echo the shell's own changes change nothing.
  func adopt(_ shell: ShellView) {
    if let sheet = shell.sheet { lastSheet = sheet }
    var drawer = drawerShown, search = searchShown, sheet = sheetShownState
    var pages = settingsShown, hidden = sidebarHiddenShown
    let changed = [
      drawer.core(shell.drawerOpen), search.core(shell.searchOpen), sheet.core(shell.sheet != nil),
      pages.core(shell.settings), hidden.core(shell.sidebarHidden),
    ].contains(true)
    guard changed else {
      (drawerShown, searchShown, sheetShownState) = (drawer, search, sheet)
      (settingsShown, sidebarHiddenShown) = (pages, hidden)
      return
    }
    withAnimation(UIAccessibility.isReduceMotionEnabled ? nil : .easeOut(duration: 0.2)) {
      (drawerShown, searchShown, sheetShownState) = (drawer, search, sheet)
      (settingsShown, sidebarHiddenShown) = (pages, hidden)
    }
  }

  /// A command whose effect is presentation: shown at once, then sent to the core, which makes the
  /// same change in its mirror.
  private func present(_ id: CommandId) {
    withAnimation(UIAccessibility.isReduceMotionEnabled ? nil : .easeOut(duration: 0.2)) {
      switch id {
      case .settingsOpen:
        if settingsShown.value.isEmpty { settingsShown.set([.root]) }
        if drawerShown.value { drawerShown.set(false) }
      case .sidebarToggle:
        sidebarHiddenShown.set(!sidebarHiddenShown.value)
      case .searchClose:
        if searchShown.value { searchShown.set(false) }
      default: break
      }
    }
  }

  /// The value after a debug launch argument (reviewers, UI tests), whatever its case:
  /// `-DatalithVault <folder>`, `-DatalithDocument <path>`, `-defaultOpenMode <mode>`.
  private static func argument(_ name: String) -> String? {
    let args = ProcessInfo.processInfo.arguments
    guard let i = args.firstIndex(where: { $0.lowercased() == name }), args.indices.contains(i + 1)
    else { return nil }
    return args[i + 1]
  }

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
      if Self.argument("-datalithvault") != nil {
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
    #if DEBUG
      // A test's "Open notes in", set in the core before its note opens.
      if let mode = Self.argument("-defaultopenmode") {
        core.dispatch(.settingSet(id: .generalOpenMode, value: mode))
      }
      if let folder = Self.argument("-datalithvault") {
        pending = Self.argument("-datalithdocument")
        picked(URL(fileURLWithPath: folder))
      }
      if let step = Self.argument("-paritywalkstep") {
        core.dispatch(.parityShow(step: step))
      }
    #endif
  }

  /// The store of the builds before the core, read once by the migration (architecture §9.3).
  private static var oldStore: UserDefaults { .standard } // parity-allow: prefs-migration

  /// The preferences of the builds before the core, handed over once (architecture §9.3): the
  /// recent vaults with their bookmarks, the open vault, and per vault its expanded folders and
  /// last file. The old keys are left as they are.
  static func legacyPrefs() -> LegacyPrefs {
    struct Saved: Decodable {
      let id: String
      let name: String
      let bookmark: Data
    }
    let defaults = oldStore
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
    guard let data = oldStore.data(forKey: "recentVaults"),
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
      failed(error)
    }
  }

  /// A platform call failed: the core shows it as an error toast.
  func failed(_ error: Error) {
    core.dispatch(.platformFailed(reason: error.localizedDescription))
  }

  /// Follows the core's vault session: a debug launch's document opens once its vault has.
  func follow(_ shell: ShellView) {
    adopt(shell)
    guard shell.vaultSession != session else { return }
    session = shell.vaultSession
    left = nil
    if shell.vaultSession != nil, let pending {
      self.pending = nil
      core.dispatch(.fileOpened(path: pending))
    }
  }

  /// Follows the core's content: the editor keeps the tapped line where it was only when a tap
  /// placed its caret.
  func follow(_ view: DocumentView) {
    if case .noteEditing(let start) = view.body, start.caret == nil { editorAnchorY = nil }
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

  /// A `datalith://` link: the core reads it, as the desktop does, once it has started.
  func receive(_ url: URL) {
    pendingLinks.append(url)
    dispatchPendingLinks()
  }

  private func dispatchPendingLinks() {
    guard restored else { return }
    let links = pendingLinks
    pendingLinks = []
    if !links.isEmpty {
      picker = false
      safariURL = nil
    }
    for url in links { core.dispatch(.deepLink(url: url.absoluteString)) }
  }

  /// ✓ and Read: a note or a Base's definition goes back through the core, which saves it.
  func done() async {
    if editing { core.dispatch(.editorKeyboardDone) }
  }

  /// Sends `action` to the core.
  func dispatch(_ action: Action) {
    if case .command(let id) = action { present(id) }
    core.dispatch(action)
  }

  func showSearch() {
    guard hasVault, !editing else { return }
    searching = true
  }

  // MARK: EffectPresenter

  func pickFolder() {
    if coreSheet || sheetShown { pickAfterSheet = true } else { picker = true }
  }

  /// The core's sheet is on screen (until its dismissal ends).
  @ObservationIgnored var sheetShown = false

  func pickThemeFile() { themePicking = true }

  /// The system share sheet with `file` of the open vault, once its text is saved; after the core's
  /// sheet it was pressed in has gone.
  func share(title: String, text: String, file: String?) {
    guard let file else { return }
    let app = core.app
    Task {
      do {
        let shared = try await Task.detached { try SharedFile.copy(of: app.sharePayload(file: file)) }.value
        guard let shared else { return }
        if coreSheet || sheetShown { shareAfterSheet = shared } else { paneSharedFile = shared }
      } catch { failed(error) }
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

/// A piece of presentation the shell decides, and the core's mirror of it. `set` changes it at
/// once and remembers the value the core will echo; `core` is given each value the core holds and
/// adopts one only when the core changed it itself, not when it echoes the shell's own change.
struct Presented<Value: Equatable> {
  private(set) var value: Value
  /// The core's value last seen.
  private var mirror: Value
  /// What the shell set and the core has not echoed yet, with when; an echo never comes when the
  /// core refuses, so these expire.
  private var sent: [(value: Value, at: Date)] = []

  init(_ value: Value) {
    self.value = value
    mirror = value
  }

  mutating func set(_ new: Value) {
    value = new
    sent.append((new, .now))
  }

  /// The core holds `held`: true when that changes what is shown.
  mutating func core(_ held: Value) -> Bool {
    guard held != mirror else { return false }
    mirror = held
    let now = Date.now
    sent.removeAll { now.timeIntervalSince($0.at) > 1 }
    if let echo = sent.firstIndex(where: { $0.value == held }) {
      sent.removeFirst(echo + 1)
      return false
    }
    sent.removeAll()
    guard value != held else { return false }
    value = held
    return true
  }
}
