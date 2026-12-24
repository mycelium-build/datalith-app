import Foundation
import Observation
import os
import SwiftUI

struct Recent: Codable, Identifiable {
  let id: String
  let name: String
  let location: String
  let bookmark: Data
  var hidden: Bool?
  var parentPath: String?

  func resolve() throws -> URL {
    var stale = false
    return try URL(
      resolvingBookmarkData: bookmark, options: .withoutUI, bookmarkDataIsStale: &stale)
  }

  struct Draft: Decodable {
    let identity: String?
    var path: String?
    var value: String
    let queued: [String]?
  }

  private static func journals(in directory: URL) throws -> [URL] {
    try FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
      .filter { $0.pathExtension == "draft" || $0.pathExtension == "cell" }
  }

  private static func legacyPath(_ url: URL, identity: String) -> String? {
    guard let path = UserDefaults.standard.string(forKey: "lastFile:" + identity) else { return nil }
    for key in [path, path + "\0task"] {
      let expected = Autosave.journalURL(identity: identity, path: key, directory: url.deletingLastPathComponent())
      if expected.lastPathComponent == url.lastPathComponent { return path }
    }
    return nil
  }

  func drafts(directory: URL = .applicationSupportDirectory) throws -> [Draft] {
    try Self.journals(in: directory).compactMap { url in
      var draft = try JSONDecoder().decode(Draft.self, from: Data(contentsOf: url))
      if let queued = draft.queued { draft.value = (queued + [draft.value]).joined(separator: "\n") }
      if draft.identity == id { return draft }
      guard draft.identity == nil, let path = Self.legacyPath(url, identity: id) else { return nil }
      draft.path = path
      return draft
    }
  }

  func titleDraft(directory: URL = .applicationSupportDirectory) throws -> (URL, Autosave.Draft)? {
    let urls: [URL]
    do {
      urls = try Self.journals(in: directory)
    } catch CocoaError.fileReadNoSuchFile {
      return nil
    }
    for url in urls where url.pathExtension == "draft" {
      guard let data = try? Data(contentsOf: url),
        var draft = try? JSONDecoder().decode(Autosave.Draft.self, from: data),
        draft.identity == id, draft.path != nil, draft.renamingTo != nil || draft.renamedFrom != nil
      else { continue }
      // The journal can move before its contents are checkpointed at the new path.
      if let target = draft.renamingTo,
        url.lastPathComponent == Autosave.journalURL(identity: id, path: target, directory: directory).lastPathComponent
      {
        draft.renamedFrom = draft.path
        draft.path = target
        draft.renamingTo = nil
      }
      return (url, draft)
    }
    return nil
  }

  static func hasDraft(
    identity: String, known: [Recent], directory: URL = .applicationSupportDirectory
  ) throws -> Bool {
    struct Owner: Decodable { let identity: String? }
    for url in try journals(in: directory) {
      let owner = try JSONDecoder().decode(Owner.self, from: Data(contentsOf: url))
      if let id = owner.identity {
        if id == identity { return true }
        continue
      }
      // A legacy journal of unknown origin cannot establish that an identity has no drafts.
      if !known.contains(where: { $0.id != identity && legacyPath(url, identity: $0.id) != nil }) {
        return true
      }
    }
    return false
  }

  static func backups(identity: String) async throws -> [RecoveryCopy] {
    for delay in [100, 300, 600] {
      do { return try privateRecoveryCopies(identity: identity) } catch {
        try await Task.sleep(for: .milliseconds(delay))
      }
    }
    return try privateRecoveryCopies(identity: identity)
  }

  static func reconnect(
    _ url: URL, among known: [Recent], reopening: String?,
    directory: URL = .applicationSupportDirectory
  ) async throws -> (Recent, Set<String>) {
    var hidden = Set<String>()
    let recent = try identify(url, among: known, reopening: reopening) { id in
      hidden.insert(id)
      return true
    }
    for id in hidden {
      guard try !hasDraft(identity: id, known: known, directory: directory),
        try await backups(identity: id).isEmpty
      else { throw VaultError.Conflict }
    }
    return (recent, hidden)
  }

  static func identify(
    _ url: URL, among recents: [Recent], reopening: String? = nil,
    canHide: (String) -> Bool = { _ in false }
  ) throws -> Recent {
    let matches = recents.filter { recent in
      guard let previous = try? recent.resolve() else { return false }
      return previous.standardizedFileURL == url.standardizedFileURL
    }
    let visible = matches.filter { $0.hidden != true }
    if let reopening, !matches.contains(where: { $0.id == reopening }) {
      for other in visible {
        guard recents.contains(where: { $0.id == reopening }), canHide(other.id)
        else { throw VaultError.Conflict }
      }
    }
    let identity = reopening ?? visible.first?.id ?? matches.first?.id
    return Recent(
      id: identity ?? UUID().uuidString, name: url.lastPathComponent,
      location: FileManager.default.displayName(atPath: url.deletingLastPathComponent().path),
      bookmark: try url.bookmarkData(), parentPath: url.deletingLastPathComponent().path)
  }

  static func locationDescription(_ path: String) -> String {
    let parts = (path as NSString).pathComponents
    if let local = parts.lastIndex(of: "File Provider Storage") {
      let device = text(key: UIDevice.current.userInterfaceIdiom == .pad ? .localTablet : .localPhone)
      return ([device] + parts.dropFirst(local + 1)).joined(separator: "/")
    }
    return path
  }

  var displayLocation: String {
    if let parent = parentPath ?? (try? resolve().deletingLastPathComponent().path) {
      return Self.locationDescription(parent)
    }
    if location == "File Provider Storage" {
      return text(key: UIDevice.current.userInterfaceIdiom == .pad ? .localTablet : .localPhone)
    }
    return UUID(uuidString: location) == nil && !location.isEmpty ? location : text(key: .files)
  }
}

extension MobileCatalog {
  func nextRelocation(after shown: [String]) throws -> [String] {
    let cleared = try acknowledgeRelocation(paths: shown)
    let next = try pendingRelocation()
    if !cleared && next.elementsEqual(shown, by: { $0.utf8.elementsEqual($1.utf8) }) {
      return []
    }
    return next
  }
}

extension Entry {
  var canOpen: Bool { readable || icon == "image" }
}

@MainActor @Observable final class Vault {
  // A session supplied by launch arguments must not replace the simulator’s saved folders.
  private let sessionDefaults: UserDefaults? =
    UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["recents"] == nil
    ? .standard : nil

  let preferences: Preferences
  var name = ""
  var entries: [Entry] = [] { didSet { generation += 1 } }
  var loading = false
  var downloading: String?
  func cancelDownload() {
    preparing?.cancel()
    opening?.cancel()
    downloading = nil
  }
  var lostAccess = false
  var taskEditing: Bool { taskDraft?.line != nil }
  private var sessionKey: String { activeID ?? "documentation" }
  private var fileKey: String { "lastFile:" + sessionKey }
  var current: Entry? {
    didSet {
      if oldValue != current {
        olderCopy = false
        taskDeletion = nil
        baseUndo = nil
        pendingCell = nil
      }
      if !name.isEmpty { sessionDefaults?.set(current?.path, forKey: fileKey) }
    }
  }

  struct LinkRequest {
    let identity: String
    let name: String
    let path: String
  }

  var linkRequest: LinkRequest?
  var copiedLink: UUID?
  private var routing: Task<Void, Never>?

  // Prefer a name that will work across devices. Use the private identifier
  // only when the name alone cannot identify a single grant.
  private var linkVaults: [(key: String, id: String, name: String)] {
    let docs = openDocumentation().vault
    let known = recents
    return [(docs, "documentation", docs)] + known.map { item in
      let unique = item.name != docs && !known.contains {
        $0.id != item.id && ($0.name == item.name || $0.id == item.name)
      }
      return (unique ? item.name : item.id, item.id, item.name)
    }
  }

  func link(for entry: Entry) -> String? {
    guard !name.isEmpty, entry.canOpen, let vault = linkVaults.first(where: { $0.id == sessionKey })
    else { return nil }
    return datalithLink(vault: vault.key, path: entry.path)
  }

  func receive(_ url: URL) {
    routing?.cancel()
    let known = linkVaults
    switch incomingLink(url: url.absoluteString, knownVaults: known.map(\.key)) {
    case .launch: return
    case .invalid: error = text(key: .invalidDatalithLink)
    case .unknownVault: error = text(key: .unknownVault)
    case .openNote(let key, let path):
      guard let target = known.first(where: { $0.key == key }) else { return }
      let request = LinkRequest(identity: target.id, name: target.name, path: path)
      routing = Task {
        // Cold launch may still be restoring a draft or the last document.
        while busy {
          do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
        }
        await opening?.value
        guard !Task.isCancelled else { return }
        if taskDraft != nil || cell != nil || newTitle != nil || conflict || busy {
          error = text(key: .finishEditingFirst)
        } else if editing || (target.id != sessionKey && target.id != "documentation") {
          linkRequest = request
        } else {
          openLink(request)
        }
      }
    }
  }

  func openLink(_ request: LinkRequest) {
    guard !busy, taskDraft == nil, cell == nil, newTitle == nil, !conflict else {
      error = text(key: .finishEditingFirst)
      return
    }
    if editing {
      finishEditing { self.openLink(request) }
    } else if sessionKey == request.identity && !name.isEmpty {
      readLink(request.path)
    } else if request.identity == "documentation" {
      documentation(link: request.path)
    } else if let recent = recents.first(where: { $0.id == request.identity }) {
      load(reopening: recent.id, link: request.path) { try recent.resolve() }
    } else {
      error = text(key: .unknownVault)
    }
  }

  private func readLink(_ path: String) {
    guard let entry = entries.first(where: { $0.canOpen && $0.path.utf8.elementsEqual(path.utf8) }) else {
      error = text(key: .invalidDatalithLink)
      return
    }
    closeSearch()
    select(entry, external: true)
  }

  func resume() {
    guard name.isEmpty, let id = UserDefaults.standard.string(forKey: "lastVault") else { return }
    if let recent = recents.first(where: { $0.id == id }) {
      reopen(recent)
    } else if id == "documentation" {
      documentation()
    }
  }

  private func restoreFile(fallback: String? = nil, recovered: String? = nil) {
    expanded = Set(UserDefaults.standard.stringArray(forKey: "folders:" + sessionKey) ?? [])
    sessionDefaults?.set(sessionKey, forKey: "lastVault")
    guard let path = recovered ?? UserDefaults.standard.string(forKey: fileKey) ?? fallback else { return }
    if let entry = entries.first(where: { $0.path == path && $0.canOpen }) {
      select(entry)
    } else if let activeID, Autosave.hasDraft(identity: activeID, path: path) {
      Task {
        let entry = await Task.detached {
          fileTree(files: [path], folders: []).first { $0.path == path }
        }.value
        if let entry, activeID == self.activeID, current == nil { select(entry) }
      }
    }
  }

  var source = "" {
    didSet { if passage != nil && source != oldValue { passage = nil } }
  }
  var search = SearchResults()
  var query = ""

  func closeSearch() {
    search.presented = false
    search.pendingReturn = nil
    search.selection = nil
    passage = nil
  }

  var passage: Passage?
  private var awaitingCurrent: Task<Void, Never>?
  private var opening: Task<Void, Never>?
  private struct Visit {
    var entry: Entry
    let page: PagePlace
  }

  private var past: [Visit] = []
  private var future: [Visit] = []
  private(set) var page = PagePlace()
  var history: [Entry] {
    get { past.map(\.entry) }
    set { past = newValue.map { Visit(entry: $0, page: PagePlace()) } }
  }
  var forward: [Entry] {
    get { future.map(\.entry) }
    set { future = newValue.map { Visit(entry: $0, page: PagePlace()) } }
  }

  private func updateVisits(_ transform: (Entry) -> Entry?) {
    func updated(_ visit: Visit) -> Visit? {
      transform(visit.entry).map { Visit(entry: $0, page: visit.page) }
    }
    past = past.compactMap(updated)
    future = future.compactMap(updated)
  }
  var expanded: Set<String> = [] {
    didSet {
      if !name.isEmpty {
        sessionDefaults?.set(Array(expanded), forKey: "folders:" + sessionKey)
      }
    }
  }
  var filesPosition = ScrollPosition(idType: String.self)
  var lastDrawerFile: String?
  var cell: CellDraft?
  var baseUndo: BaseEdit?
  var pendingCell: CellBackup?
  private var cellJournal: URL? {
    guard let activeID, let current, current.icon == "base" else { return nil }
    return Autosave.journalURL(identity: activeID, path: current.path, directory: .applicationSupportDirectory)
      .deletingPathExtension().appendingPathExtension("cell")
  }

  func restoreCell() {
    guard cell == nil, let journal = cellJournal, FileManager.default.fileExists(atPath: journal.path) else { return }
    do {
      let backup = try JSONDecoder().decode(CellBackup.self, from: Data(contentsOf: journal))
      guard backup.identity == activeID else { throw VaultError.Conflict }
      pendingCell = backup
    }
    catch { self.error = text(key: .unavailable) }
  }

  func beginCell(_ request: BaseRequest, record: BaseRecord, column: Int) {
    guard !busy, cell == nil, pendingCell == nil else { return }
    guard record.cells.indices.contains(column), record.cells[column].editable, !readOnly, let core, let activeID, let journal = cellJournal else {
      error = text(key: .readOnlyCell)
      return
    }
    guard !FileManager.default.fileExists(atPath: journal.path) else { restoreCell(); return }
    cancelDownload()
    busy = true
    Task {
      defer { busy = false }
      guard await prepare([record.path]), self.core === core, journal == cellJournal else { return }
      do {
        let expected = try await Task.detached { try core.readText(path: record.path) }.value
        guard self.core === core, journal == cellJournal, request.state() == .ready else { return }
        cell = try CellDraft(
          request: request, record: record, column: column, expected: expected, journal: journal,
          identity: activeID, session: core)
      } catch { self.error = text(key: .currentUnavailable) }
    }
  }

  func cancelCell() {
    guard !busy, let cell else { return }
    do {
      try cell.clear()
      self.cell = nil
      generation += 1
    } catch { self.error = text(key: .unavailable) }
  }

  func saveCell() {
    guard !busy, let cell, cell.validation == nil, let core else { return }
    guard cell.changed else { cancelCell(); return }
    busy = true
    Task {
      defer { busy = false }
      guard await prepare([cell.path]), self.core === core, self.cell === cell else { return }
      do {
        let submitted = cell.value
        let edit = try await Task.detached {
          try cell.save(submitted, in: core)
        }.value
        guard self.core === core, self.cell === cell else { return }
        if edit.relocation() != nil || !edit.source().utf8.elementsEqual(edit.original().utf8) {
          baseUndo = edit
        }
        guard cell.value.utf8.elementsEqual(submitted.utf8) else {
          cell.conflict = true
          return
        }
        try cell.clear()
        self.cell = nil
        generation += 1
      } catch VaultError.Conflict { cell.conflict = true }
      catch VaultError.ReadOnly { self.error = text(key: .readOnlyCell) }
      catch { self.error = text(key: .unavailable) }
    }
  }

  func discardPendingCell() {
    guard !busy, pendingCell != nil, let journal = cellJournal else { return }
    do {
      try FileManager.default.removeItem(at: journal)
      pendingCell = nil
    } catch { self.error = text(key: .unavailable) }
  }

  func keepCellCopy(open: Bool) {
    guard !busy, let core, let journal = cellJournal, let backup = cell?.backup else { return }
    busy = true
    Task {
      defer { busy = false }
      do {
        let path = try await Task.detached { try backup.saveCopy(in: core) }.value
        let tree = try await Task.detached { try core.entries() }.value
        guard self.core === core, journal == cellJournal else { return }
        if FileManager.default.fileExists(atPath: journal.path) { try FileManager.default.removeItem(at: journal) }
        entries = tree
        cell = nil
        if open, let copy = tree.first(where: { $0.path.utf8.elementsEqual(path.utf8) }) {
          select(copy)
        } else {
          conflictCopies = [path]
          foreground()
        }
      } catch { self.error = text(key: .unavailable) }
    }
  }

  private func finishBoardMove(_ edit: BaseEdit, from oldPath: String, in core: MobileVault)
    async throws
  {
    guard let move = edit.relocation(), let catalog else { return }
    let tree = try await Task.detached { try core.entries() }.value
    guard self.core === core, self.catalog === catalog else { return }
    entries = tree
    if let moved = tree.first(where: { $0.path == move.path }) {
      updateVisits { $0.path == oldPath ? moved : $0 }
      if lastDrawerFile == oldPath { lastDrawerFile = moved.path }
    }
    await updateRecovery(catalog)
    guard self.core === core, self.catalog === catalog else { return }
    if !move.failed.isEmpty && relocationPaths.isEmpty {
      error = ([text(key: .partialFailure)] + move.failed).joined(separator: "\n")
    }
    updateState()
  }

  func changeBoard(_ pages: BasePages, column: UInt32, moving row: BaseRecord? = nil) {
    guard !busy, !composing, let core, let catalog, let current, current.icon == "base" else { return }
    let request = pages.request
    let reason: String?
    if let row {
      reason = request.moveCardError(row: row.index, column: column)
    } else {
      reason = pages.createReason(column)
    }
    if let reason { error = reason; return }
    guard !readOnly else { error = text(key: .cannotMoveCard); return }
    busy = true
    Task {
      defer { busy = false }
      if let row, !(await prepare([row.path])) { return }
      guard self.core === core, self.catalog === catalog, self.current == current,
        request.state() == .ready || request.state() == .empty else { return }
      do {
        if let row {
          let edit = try await Task.detached {
            try pages.move(row, to: column, in: core)
          }.value
          guard self.core === core, self.current == current else { return }
          baseUndo = edit
          try await finishBoardMove(edit, from: row.path, in: core)
        } else {
          _ = try await Task.detached { try pages.create(in: column) }.value
          guard self.core === core, self.current == current else { return }
          baseUndo = nil
          let tree = try await Task.detached { try core.entries() }.value
          guard self.core === core, self.current == current else { return }
          entries = tree
        }
        generation += 1
      } catch VaultError.CacheBusy {
        self.error = text(key: .stillLoading)
        foreground()
      } catch VaultError.Indexing {
        self.error = text(key: .stillLoading)
      } catch VaultError.Conflict {
        var message = text(key: .conflict)
        if let row, let folder = request.boardColumn(column: column)?.folder,
          let name = row.path.split(separator: "/").last
        {
          let target = (folder.isEmpty ? "" : folder + "/") + name
          let files = try? await Task.detached { try core.entries() }.value
          if let occupied = files?.first(where: { $0.path.caseInsensitiveCompare(target) == .orderedSame }) {
            message = text(key: .occupiedPath) + occupied.path
          }
        }
        guard self.core === core, self.current == current else { return }
        self.error = message
        foreground()
      } catch VaultError.ReadOnly {
        let detail = row.flatMap { request.moveCardError(row: $0.index, column: column) }
        self.error = detail ?? pages.createReason(column) ?? text(key: .cannotMoveCard)
      } catch { self.error = text(key: .unavailable) }
    }
  }

  func undoBase(_ edit: BaseEdit) {
    guard !busy, let core, edit === baseUndo else { return }
    busy = true
    Task {
      defer { busy = false }
      let oldPath = edit.path()
      guard await prepare([oldPath]), self.core === core, edit === baseUndo else { return }
      do {
        try await Task.detached { try edit.undo() }.value
        guard self.core === core, edit === baseUndo else { return }
        if let current, current.icon == "base", edit.path().utf8.elementsEqual(current.path.utf8) {
          source = edit.original()
        }
        baseUndo = nil
        try await finishBoardMove(edit, from: oldPath, in: core)
        generation += 1
      } catch VaultError.CacheBusy {
        self.error = text(key: .stillLoading)
        foreground()
      } catch VaultError.Indexing {
        self.error = text(key: .stillLoading)
      } catch VaultError.Conflict { self.error = text(key: .conflict) }
      catch { self.error = text(key: .unavailable) }
    }
  }

  var canOpenDrawer: Bool {
    !busy && cell == nil && taskDraft == nil && newTitle == nil && (autosave?.selection.length ?? 0) == 0
      && autosave?.editor?.markedTextRange == nil
  }

  func openDrawer(completion: @escaping () -> Void = {}) {
    guard canOpenDrawer else {
      completion()
      return
    }
    guard let writer = autosave else {
      drawer = true
      completion()
      return
    }
    Task {
      defer { completion() }
      let saved = await writer.flush()
      guard autosave === writer, canOpenDrawer else { return }
      guard saved else {
        if !lostAccess { conflict = true }
        return
      }
      writer.editor?.resignFirstResponder()
      drawer = true
    }
  }

  var drawer = false
  var error: String?
  var failedSave = 0
  var editing = false
  var autosave: Autosave?
  var conflict = false
  var copyFailed = false

  private var preparing: Task<Void, Error>?
  private(set) var olderCopy = false

  private func prepare(_ paths: [String]) async -> Bool {
    guard let folder else { return true }
    let task = Task {
      for path in paths {
        try Task.checkCancellation()
        if try await folder.requiresDownload(path) {
          downloading = path
          try await folder.waitForCurrent(path, timeout: .seconds(30))
        }
      }
      try Task.checkCancellation()
    }
    preparing = task
    defer {
      preparing = nil
      downloading = nil
    }
    do {
      try await task.value
      return !task.isCancelled
    } catch {
      if !task.isCancelled { self.error = text(key: .currentUnavailable) }
      return false
    }
  }

  func prepareEditor(_ action: @escaping () -> Void) {
    guard !readOnly, let core, let current, current.icon != "image", !busy else { return }
    cancelDownload()
    busy = true
    let original = source
    Task {
      defer {
        if autosave == nil && newTitle == nil { editing = false }
        busy = false
      }
      guard await prepare([current.path]), self.core === core, self.current == current else { return }
      do {
        let latest = try await Task.detached { try core.readText(path: current.path) }.value
        guard self.core === core, self.current == current, autosave == nil, taskDraft == nil else { return }
        olderCopy = false
        source = latest
        if current.icon == "todo", !original.utf8.elementsEqual(latest.utf8) {
          error = text(key: .conflict)
          return
        }
        action()
      } catch {
        if self.core === core, self.current == current { self.error = text(key: .currentUnavailable) }
      }
    }
  }

  func beginEditing(near anchor: NoteAnchor? = nil, missing: Bool = false) {
    if missing { startEditing(near: anchor, missing: true); return }
    let before = source
    prepareEditor {
      self.startEditing(near: self.source.utf8.elementsEqual(before.utf8) ? anchor : nil, missing: false)
    }
  }

  func startEditing(near anchor: NoteAnchor?, missing: Bool) {
    guard !readOnly, let core, let current, let activeID else { return }
    cancelDownload()
    do {
      let writer = try Autosave(
        session: core, identity: activeID, path: current.path, source: source, missing: missing)
      if let anchor, writer.value.utf8.elementsEqual(source.utf8), anchor.offset <= source.utf16.count {
        writer.entryAnchor = anchor
        writer.selection = NSRange(location: anchor.offset, length: 0)
      }
      writer.folder = folder
      writer.notify = { [weak self, weak writer] reason in
        guard let writer, writer === self?.autosave else { return }
        self?.failedSave += 1
        if self?.taskEditing == true {
          self?.error = text(key: reason == .Conflict ? .conflict : .taskEditFailed)
        }
        if reason == .Conflict {
          self?.conflict = true
        } else {
          if let current = self?.core { self?.checkAccess(current, writer: writer) }
        }
      }
      autosave = writer
      editing = true
      if writer.failure == .Conflict {
        conflict = true
      } else if !writer.value.utf8.elementsEqual(source.utf8) {
        writer.edit(writer.value)
      }
    } catch { self.error = text(key: .unavailable) }
  }

  func finishEditing(then action: (() -> Void)? = nil) {
    guard let writer = autosave, !busy else { return }
    busy = true
    Task {
      let saved = await writer.flush()
      guard saved else {
        busy = false
        if !lostAccess { conflict = true }
        return
      }
      if let current, current.icon == "base", let core, !source.utf8.elementsEqual(writer.expected.utf8) {
        let before = source
        let after = writer.expected
        baseUndo = await Task.detached {
          try? core.editBase(path: current.path, expected: before, source: after)
        }.value
        guard self.current == current, self.core === core, autosave === writer,
          writer.value.utf8.elementsEqual(after.utf8) else { busy = false; return }
      }
      busy = false
      source = writer.expected
      if writer.isNewNote { error = nil }
      conflict = false
      editing = false
      autosave = nil
      action?()
    }
  }

  func resolveConflict(keep: Bool) {
    guard let writer = autosave, let core, let current, !busy else { return }
    busy = true
    Task {
      defer { busy = false }
      do {
        if keep {
          let path = try await writer.copy()
          let tree = try await Task.detached { try core.entries() }.value
          guard let copy = tree.first(where: { $0.path == path }) else {
            throw VaultError.Unavailable
          }
          entries = tree
          source = writer.value
          self.current = copy
          past.append(Visit(entry: current, page: page))
          page = PagePlace()
          future = []
          updateState()
        } else {
          source = try await writer.reload()
          entries = try await Task.detached { try core.entries() }.value
          updateState()
        }
        autosave = nil
        editing = false
        conflict = false
      } catch {
        conflict = false
        copyFailed = true
      }
    }
  }

  func finishConflict(matching bytes: Data) {
    guard !busy, let writer = autosave, writer.value.utf8.elementsEqual(bytes),
      let current, let core
    else { return }
    busy = true
    Task {
      defer { busy = false }
      let latest = try? await Task.detached { try core.readText(path: current.path) }.value
      guard writer === autosave, writer.value.utf8.elementsEqual(bytes) else { return }
      do {
        try writer.discard()
        autosave = nil
        editing = false
        conflict = false
        copyFailed = false
        source = latest ?? ""
        if latest == nil {
          self.current = nil
          drawer = true
        }
      } catch { self.error = text(key: .unavailable) }
    }
  }

  private(set) var backgroundTask = UIBackgroundTaskIdentifier.invalid
  private var flushing = false
  private var pendingForeground = false

  private func endBackgroundTask() {
    if pendingForeground && !busy && !flushing { foreground() }
    guard backgroundTask != .invalid else { return }
    UIApplication.shared.endBackgroundTask(backgroundTask)
    backgroundTask = .invalid
  }

  func flushBackground() {
    Task { await protectCache() }
    guard busy || autosave != nil else { return }
    if backgroundTask == .invalid {
      backgroundTask = UIApplication.shared.beginBackgroundTask { [weak self] in
        self?.endBackgroundTask()
      }
    }
    guard let writer = autosave, !flushing else { return }
    flushing = true
    Task {
      if taskEditing, writer.failure == .Unavailable { error = nil }
      _ = await writer.flush()
      flushing = false
      if !busy { endBackgroundTask() }
    }
  }
  private var taskJournalFailed = false
  var taskDraft: TaskDraft? {
    didSet {
      guard taskDraft?.template == nil, let url = taskJournal else { return }
      do {
        try TaskDraft.store(taskDraft, at: url, identity: activeID, path: current?.path)
        taskJournalFailed = false
      } catch {
        taskJournalFailed = true
        self.error = text(key: .unavailable)
      }
    }
  }
  private var taskJournal: URL? {
    guard let activeID, let current, current.icon == "todo" else { return nil }
    return Autosave.journalURL(
      identity: activeID, path: current.path + "\0task", directory: .applicationSupportDirectory)
  }
  var taskText: String {
    get { taskDraft?.value ?? "" }
    set {
      if let template = taskDraft?.template {
        editDescription(newValue, in: template)
      } else {
        taskDraft?.value = newValue
      }
    }
  }
  var adding: Bool { taskDraft != nil && !taskEditing }
  var composing: Bool { editing || adding || cell != nil }
  private var knownVaults =
    (try? JSONDecoder().decode(
      [Recent].self, from: UserDefaults.standard.data(forKey: "recents") ?? Data())) ?? []
  {
    didSet { sessionDefaults?.set(try? JSONEncoder().encode(knownVaults), forKey: "recents") }
  }
  var recents: [Recent] {
    get { knownVaults.filter { $0.hidden != true } }
    set {
      let visible = Set(newValue.map(\.id))
      let removed = knownVaults.filter { !visible.contains($0.id) }
      knownVaults =
        newValue
        + removed.map {
          var hidden = $0
          hidden.hidden = true
          return hidden
        }
    }
  }
  var reconnecting: Recent?
  var picked: URL?

  func beginPicking(continuing recent: Recent? = nil) {
    picked = nil
    reconnecting = recent
  }

  func cancelPicking() {
    reconnecting = nil
    picked = nil
  }

  func requestRemoval(_ recent: Recent, directory: URL = .applicationSupportDirectory) async -> Recent? {
    guard recent.id != activeID else { return nil }
    let known = knownVaults
    do {
      let hasCopies = try await Task.detached {
        if try Recent.hasDraft(identity: recent.id, known: known, directory: directory) { return true }
        return try await !Recent.backups(identity: recent.id).isEmpty
      }.value
      guard recent.id != activeID, recents.contains(where: { $0.id == recent.id }) else { return nil }
      if hasCopies { return recent }
      recents.removeAll { $0.id == recent.id }
    } catch { self.error = text(key: .unavailable) }
    return nil
  }

  private(set) var lostVault: Recent?
  private func accessLost(_ id: String?) {
    lostVault = knownVaults.first { $0.id == id }
    lostAccess = true
  }
  private var folder: Folder?
  private var root: URL? { folder?.root }
  var conflictCopies: [String] = []
  private(set) var undoOptions: [UndoOption] = []
  private(set) var recoveryCopies: [RecoveryCopy] = []

  private(set) var relocationPaths: [String] = []

  func acknowledge(_ shown: [String]) {
    relocationPaths = []
    guard let catalog, !readOnly else { return }
    Task {
      do {
        let next = try await Task.detached { try catalog.nextRelocation(after: shown) }.value
        if catalog === self.catalog { relocationPaths = next }
      } catch {
        if catalog === self.catalog { self.error = text(key: .unavailable) }
      }
    }
  }

  private func protectCache() async {
    guard let identity = activeID else { return }
    do {
      try await Task.detached(priority: .utility) { try PrivateFiles.protect(identity: identity) }.value
    } catch {
      if activeID == identity { self.error = text(key: .unavailable) }
    }
  }

  // Refresh and file operations can finish together. Each catalog call takes the
  // same nonblocking journal lock, so read one snapshot at a time off the main actor.
  private actor RecoveryReader {
    func read(_ index: MobileCatalog, writable: Bool) throws -> ([RecoveryCopy], [UndoOption], [String]) {
      (
        try index.recoveryCopies(), writable ? try index.undoOptions() : [],
        try index.pendingRelocation()
      )
    }
  }

  private let recoveryReader = RecoveryReader()

  private func updateRecovery(_ index: MobileCatalog) async {
    do {
      let (copies, undo, pending) = try await recoveryReader.read(index, writable: !readOnly)
      guard !Task.isCancelled, index === catalog else { return }
      recoveryCopies = copies
      undoOptions = undo
      if relocationPaths.isEmpty { relocationPaths = pending }
      await protectCache()
    } catch {
      if index === catalog { self.error = text(key: .unavailable) }
    }
  }
  private var core: MobileVault?

  init(core: MobileVault? = nil, identity: String? = nil, folder: Folder? = nil,
       preferences: Preferences = Preferences()) {
    self.preferences = preferences
    self.folder = folder
    if folder != nil { readOnly = false }
    self.core = core
    activeID = identity
  }
  private(set) var catalog: MobileCatalog?
  private(set) var indexState = IndexState.loading
  private(set) var skipped: [String] = []
  private var verification: Task<Void, Never>?
  private(set) var generation = 0
  var verificationPaused = false {
    didSet { catalog?.setVerificationPaused(paused: verificationPaused) }
  }

  private func verify(_ index: MobileCatalog) {
    verification?.cancel()
    verification = Task {
      while !Task.isCancelled, index === catalog {
        let progress = await Task.detached { index.verificationRemaining() }.value
        guard !Task.isCancelled, index === catalog else { return }
        switch progress.state {
        case .finished:
          let paths = await Task.detached { index.skippedFiles() }.value
          guard !Task.isCancelled, index === catalog else { return }
          skipped = paths
          generation += 1
          await protectCache()
          return
        case .failed:
          indexState = .error
          return
        case .notStarted, .paused, .running: try? await Task.sleep(for: .milliseconds(500))
        }
      }
    }
  }
  private var indexing: Task<Void, Never>?
  private var treeReady = false

  private func updateState() {
    guard let catalog, indexState != .loading else { return }
    Task {
      let (state, busy) = await Task.detached { (catalog.state(), catalog.cacheBusy()) }.value
      guard self.catalog === catalog, indexState != .loading else { return }
      if state == .error && busy { foreground() } else { indexState = state }
    }
  }

  func foreground() {
    pendingForeground = busy || flushing
    guard !pendingForeground, let session = core else { return }
    folder?.refreshStorage()
    let pending = indexing
    Task {
      if let file = current { await reread(file, session: session) }
      await pending?.value
      guard session === core, pending == indexing else { return }
      refreshIndex()
    }
  }

  private func reconcile(_ tree: [Entry], session: MobileVault) async {
    let paths = Set(tree.map(\.path))
    entries = tree
    updateVisits { paths.contains($0.path) ? $0 : nil }
    expanded.formIntersection(paths)
    guard let file = current else { return }
    if let folder, (try? await Task.detached { try folder.stale(file.path) }.value) == true,
      current == file, session === core, !Task.isCancelled
    {
      observeDownload(file, provider: folder, session: session)
    }
    guard !Task.isCancelled, current == file, !composing, !taskEditing, !busy else { return }
    guard paths.contains(file.path) else {
      current = nil
      source = ""
      drawer = true
      return
    }
    await reread(file, session: session)
  }

  private func reread(_ file: Entry, session: MobileVault) async {
    guard !composing, !taskEditing, !busy else { return }
    let original = source
    let value = try? await Task.detached { try Self.read(file, core: session) }.value
    guard !Task.isCancelled, session === core, current == file, !composing, !taskEditing, !busy,
      source.utf8.elementsEqual(original.utf8)
    else { return }
    if let value { source = value } else { error = text(key: .unavailable) }
  }

  private func refreshIndex() {
    guard !name.isEmpty else { return }
    let session = core
    let identity = activeID
    let previous = catalog
    verification?.cancel()
    indexing?.cancel()
    indexState = .loading
    treeReady = previous != nil
    indexing = Task {
      do {
        let index = try await Task.detached {
          if let previous { return previous }
          if let session, let identity { return try session.openCatalog(identity: identity) }
          return try documentationCatalog()
        }.value
        guard !Task.isCancelled else { return }
        catalog = index
        index.setVerificationPaused(paused: verificationPaused)
        var refresh = previous != nil
        var state: IndexState
        while true {
          try Task.checkCancellation()
          if refresh {
            do {
              try await Task.detached { try index.refresh() }.value
            } catch VaultError.CacheBusy {
              try await Task.sleep(for: .milliseconds(250))
              continue
            }
            refresh = false
          }
          let busy: Bool
          (state, busy) = await Task.detached { (index.state(), index.cacheBusy()) }.value
          guard !Task.isCancelled, catalog === index else { return }
          if state == .error && busy {
            try await Task.sleep(for: .milliseconds(250))
            refresh = true
            continue
          }
          if state != .loading { break }
          if !treeReady, let tree = await Task.detached(operation: { index.scanTree() }).value {
            guard !Task.isCancelled, catalog === index else { return }
            entries = tree
            treeReady = true
          }
          try await Task.sleep(for: .milliseconds(50))
        }
        guard !Task.isCancelled, catalog === index else { return }
        treeReady = true
        let unavailable = await Task.detached { index.skippedFiles() }.value
        guard !Task.isCancelled else { return }
        if let session {
          let tree = try await Task.detached { try session.entries() }.value
          guard !Task.isCancelled else { return }
          await reconcile(tree, session: session)
          guard !Task.isCancelled else { return }
        }
        indexState = state
        skipped = unavailable
        generation += 1
        if state == .ready { verify(index) }
        if session != nil { await updateRecovery(index) }
        guard !Task.isCancelled else { return }
        if let folder, let session, !readOnly, !folder.isLocal {
          let paths = versionPaths
          let result = await Task.detached {
            folder.preserveVersions(in: session, paths: paths)
          }.value
          guard !Task.isCancelled, core === session else { return }
          if !result.copies.isEmpty {
            conflictCopies = result.copies
            let tree = try await Task.detached { try session.entries() }.value
            guard !Task.isCancelled else { return }
            entries = tree
            updateState()
          }
          if !result.failed.isEmpty {
            error = ([text(key: .conflict)] + result.failed).joined(separator: "\n")
          }
        }
      } catch {
        guard !Task.isCancelled else { return }
        indexState = .error
        if let session { checkAccess(session) }
      }
    }
  }

  private func checkAccess(_ session: MobileVault, writer: Autosave? = nil) {
    Task {
      let accessible = await Task.detached { (try? session.entries()) != nil }.value
      guard core === session else { return }
      if let writer, writer !== autosave { return }
      if !accessible {
        if writer != nil { conflict = false }
        accessLost(activeID)
      } else if writer?.failure != nil {
        conflict = true
      } else {
        error = text(key: .unavailable)
      }
    }
  }

  private(set) var readOnly = true
  private(set) var activeID: String?
  var files: [String] { entries.filter(\.canOpen).map(\.path) }
  var versionPaths: [String] { entries.filter { !$0.folder }.map(\.path) }

  func close() {
    awaitingCurrent?.cancel()
    verification?.cancel()
    sessionDefaults?.removeObject(forKey: "lastVault")
    skipped = []
    activeID = nil
    cell = nil
    taskDraft = nil
    lostAccess = false
    loading = false
    indexing?.cancel()
    cancelDownload()
    deleted = nil
    search = SearchResults()
    query = ""
    passage = nil
    catalog = nil
    core = nil
    readOnly = true
    folder = nil
    conflictCopies = []
    recoveryCopies = []
    undoOptions = []
    relocationPaths = []
    name = ""
    current = nil
    source = ""
    entries = []
    past = []
    future = []
    page = PagePlace()
    expanded = []
    filesPosition = ScrollPosition(idType: String.self)
    lastDrawerFile = nil
    drawer = false
  }

  func documentation(link: String? = nil) {
    guard !busy else { return }
    busy = true
    Task { @MainActor in
      loading = true
      let (welcome, tree) = await Task.detached {
        (openDocumentation(), fileTree(files: documentationPaths(), folders: []))
      }.value
      close()
      name = welcome.vault
      entries = tree
      if let link { readLink(link) } else { restoreFile(fallback: "Welcome.md") }
      busy = false
      refreshIndex()
    }
  }

  func reopen(_ recent: Recent) {
    load(reopening: recent.id) { try recent.resolve() }
  }

  func open(_ url: URL, continuing recent: Recent? = nil) { load(reopening: recent?.id) { url } }

  private func load(reopening: String? = nil, link: String? = nil, _ resolve: @escaping () throws -> URL) {
    guard !busy else { return }
    busy = true
    Task { @MainActor in
      loading = true
      defer {
        busy = false
        loading = false
      }
      do {
        let known = knownVaults
        let (provider, recent, locked, session, tree, hidden) = try await Task.detached {
          let url = try resolve()
          guard url.startAccessingSecurityScopedResource() else { throw VaultError.Unavailable }
          let recent: Recent
          let hidden: Set<String>
          do {
            (recent, hidden) = try await Recent.reconnect(url, among: known, reopening: reopening)
          } catch {
            url.stopAccessingSecurityScopedResource()
            throw error
          }
          let record = Autosave.journalURL(
            identity: recent.id, path: "", directory: .applicationSupportDirectory
          ).deletingPathExtension().appendingPathExtension("stage")
          let provider = Folder(root: url, stageRecord: record)
          let locked = try url.resourceValues(forKeys: [.isWritableKey]).isWritable == false
          let session = MobileVault(provider: provider, readOnly: locked)
          return (provider, recent, locked, session, try session.entries(), hidden)
        }.value
        if composing || taskEditing {
          guard recent.id == activeID else { throw VaultError.Unavailable }
          guard !locked else { throw VaultError.Unavailable }
          baseUndo = nil
          if let cell {
            if cell.changed { cell.conflict = true } else { self.cell = nil }
          }
          core = session
          folder = provider
          name = recent.name
          entries = tree
          catalog = nil
          recents = [recent] + recents.filter { $0.id != recent.id && !hidden.contains($0.id) }
          autosave?.session = session
          autosave?.folder = provider
          flushBackground()
          refreshIndex()
          return
        }
        close()
        core = session
        readOnly = locked
        folder = provider
        activeID = recent.id
        name = recent.name
        entries = tree
        recents = [recent] + recents.filter { $0.id != recent.id && !hidden.contains($0.id) }
        drawer = true
        refreshIndex()
        var recovered: String?
        if !locked, let (url, draft) = try await Task.detached(operation: { try recent.titleDraft() }).value,
          let original = draft.path
        {
          // The catalog repairs interrupted moves (including case-only staging) before restoring text.
          await indexing?.value
          let tree = try await Task.detached { try session.entries() }.value
          entries = tree
          if let target = draft.renamingTo, let entry = tree.first(where: { $0.path == original }) {
            // Keep the pending journal intact until the catalog has published the move.
            provider.titleRename.withLock { $0 = (original, target) }
            defer { provider.titleRename.withLock { $0 = nil } }
            do {
              guard let catalog, !entry.folder, await prepare([original]) else { throw VaultError.Unavailable }
              let source = try await Task.detached { try session.readText(path: original) }.value
              guard source.utf8.elementsEqual(draft.expected.utf8) else { throw VaultError.Conflict }
              let action = FileOperation.rename(entry, (target as NSString).lastPathComponent)
              let (_, failures) = try await apply(action, in: session, catalog: catalog)
              updateState()
              await updateRecovery(catalog)
              if !failures.isEmpty && relocationPaths.isEmpty {
                error = ([text(key: .partialFailure)] + failures).joined(separator: "\n")
              }
            } catch {
              self.error = Self.titleError(error, target: target)
            }
            entries = try await Task.detached { try session.entries() }.value
          }
          let path = Self.titleEntry(in: entries, original: original, target: draft.renamingTo)?.path ?? original
          _ = try Autosave.moveJournal(identity: recent.id, from: url, to: path)
          sessionDefaults?.removeObject(forKey: "newTitle:" + recent.id + "/" + (draft.renamedFrom ?? original))
          recovered = path
        }
        if let link { readLink(link) } else { restoreFile(recovered: recovered) }
      } catch VaultError.Conflict {
        error = text(key: .alreadyInRecents)
      } catch {
        accessLost(reopening)
      }
    }
  }

  nonisolated static func read(_ entry: Entry, core: MobileVault?) throws -> String {
    if entry.icon == "image" { return "" }
    if let core { return try core.readText(path: entry.path) }
    guard let value = documentationFile(name: entry.path) else {
      throw CocoaError(.fileReadNoSuchFile)
    }
    return value
  }

  func select(_ entry: Entry, travel: Int = 0, hit: RankedHit? = nil, creating: Bool = false, external: Bool = false) {
    guard cell == nil else { return }
    guard entry.canOpen else {
      error = text(key: .unsupported)
      return
    }
    if editing {
      finishEditing { self.select(entry, travel: travel, hit: hit, creating: creating, external: external) }
      return
    }
    cancelDownload()
    let selection = hit.map { Passage(hit: $0, query: query) }
    search.selection = selection?.id
    let session = core
    let provider = folder
    opening = Task { @MainActor in
      do {
        if let provider {
          let pending = try await Task.detached { try provider.needsDownload(entry.path) }.value
          guard !Task.isCancelled else { return }
          if pending {
            downloading = entry.path
            defer { if !Task.isCancelled { downloading = nil } }
            try await provider.download(entry.path)
            try Task.checkCancellation()
            foreground()
          }
        }
        if let activeID, Autosave.hasDraft(identity: activeID, path: entry.path) {
          while !treeReady && indexState == .loading && indexing != nil {
            try await Task.sleep(for: .milliseconds(25))
          }
          try Task.checkCancellation()
        }
        let stale = try await Task.detached { try provider?.stale(entry.path) == true }.value
        let value = try await Task.detached { try Self.read(entry, core: session) }.value
        guard !Task.isCancelled, !composing else { return }
        if let current {
          let leaving = Visit(entry: current, page: page)
          if travel < 0 {
            guard past.count >= -travel, past[past.count + travel].entry == entry else { return }
            future.append(leaving)
            future.append(contentsOf: past.suffix(-travel - 1).reversed())
            past.removeLast(-travel - 1)
            page = past.removeLast().page
          } else if travel > 0 {
            guard future.count >= travel, future[future.count - travel].entry == entry else { return }
            past.append(leaving)
            past.append(contentsOf: future.suffix(travel - 1).reversed())
            future.removeLast(travel - 1)
            page = future.removeLast().page
          } else if current != entry {
            past.append(leaving)
            future = []
            page = PagePlace()
          }
        } else {
          page = PagePlace()
        }
        source = value
        passage = search.selection == selection?.id ? selection : nil
        current = entry
        awaitingCurrent?.cancel()
        olderCopy = stale
        if stale, let provider, let session {
          observeDownload(entry, provider: provider, session: session)
        }
        if external {
          sessionDefaults?.set(sessionKey, forKey: "lastVault")
          drawer = false
          return
        }
        let pendingTitle = titleKey.flatMap { UserDefaults.standard.string(forKey: $0) }
        let hasBody = activeID.map { Autosave.hasDraft(identity: $0, path: entry.path) } == true
        if hasBody && pendingTitle != nil { newTitle = nil }
        if !readOnly && !hasBody && (creating || pendingTitle != nil) {
          startEditing(near: nil, missing: false)
          if autosave != nil { newTitle = pendingTitle ?? entry.title }
        } else if !readOnly, let taskJournal {
          do {
            if let activeID, Autosave.hasDraft(identity: activeID, path: entry.path) {
              startEditing(near: nil, missing: false)
              if !conflict { finishEditing() }
            } else if let draft = try TaskDraft.read(at: taskJournal, source: source) {
              if draft.line == nil {
                taskDraft = draft
                saveSubmitted()
              } else { beginTask(draft) }
            }
          } catch {
            self.error = text(key: .unavailable)
          }
        } else if hasBody || documentMode(preference: preferences.opening.mode, path: entry.path,
                                          readOnly: readOnly, created: creating) == .editing {
          beginEditing()
        }
        if !search.presented {
          var parent = entry.parent
          while !parent.isEmpty {
            expanded.insert(parent)
            parent = (parent as NSString).deletingLastPathComponent
          }
        }
        drawer = false
      } catch {
        guard !Task.isCancelled, !composing else { return }
        if external {
          self.error = text(key: .invalidDatalithLink)
        } else if let activeID, Autosave.hasDraft(identity: activeID, path: entry.path), !readOnly {
          source = ""
          current = entry
          drawer = false
          beginEditing(missing: true)
        } else if let session {
          checkAccess(session)
        } else {
          self.error = text(key: .unavailable)
        }
      }
    }
  }

  func observeDownload(_ entry: Entry, provider: Folder, session: MobileVault) {
    awaitingCurrent?.cancel()
    olderCopy = true
    awaitingCurrent = Task {
      do {
        try await provider.waitForCurrent(entry.path)
        guard !Task.isCancelled, core === session, current == entry else { return }
        olderCopy = false
        if let writer = autosave { try await writer.checkDownloadedVersion() }
        guard !Task.isCancelled, core === session, current == entry else { return }
        await reconcile(entries, session: session)
        foreground()
      } catch {
        if !Task.isCancelled, core === session, current == entry { olderCopy = true }
      }
    }
  }

  func follow(_ target: String) {
    let names = files
    let path = current?.path ?? ""
    cancelDownload()
    opening = Task {
      let destination = await Task.detached {
        linkPath(files: names, current: path, target: target)
      }.value
      guard !Task.isCancelled else { return }
      if let entry = entries.first(where: { $0.path == destination }) {
        select(entry)
      } else {
        error = text(key: .unavailable)
      }
    }
  }

  func saveSubmitted(success: @escaping () -> Void = {}) {
    guard !busy, let input = taskDraft?.queued?.first else { return }
    save(retryAddition: true, { addTask(source: $0, input: input) }) {
      self.taskDraft?.acknowledge()
      success()
      self.saveSubmitted(success: success)
    }
  }

  func save(
    retryAddition: Bool = false, _ transform: @escaping (String) -> String,
    success: @escaping () -> Void
  ) {
    guard let core, let current, !busy else { return }
    let original = source
    cancelDownload()
    busy = true
    Task {
      var saved = false
      defer {
        busy = false
        if saved { success() }
      }
      guard await prepare([current.path]), self.core === core, self.current == current else { return }
      var retry = retryAddition
      do {
        guard retry || source.utf8.elementsEqual(original.utf8) else { throw VaultError.Conflict }
        let queued = retryAddition && taskDraft?.queued?.first != nil
        if queued, let previous = taskDraft?.writing {
          // A download or an interrupted write can leave the displayed source behind the file.
          let (latest, committed) = try await Task.detached {
            let latest = try core.readText(path: current.path)
            return (latest, previous.matches(latest))
          }.value
          guard self.current == current, self.core === core else { return }
          source = latest
          if committed { saved = true; return }
        }
        while true {
          let expected = source
          do {
            let (value, checkpoint) = await Task.detached {
              let value = transform(expected)
              return (value, queued ? TaskDraft.Append(value) : nil)
            }.value
            guard self.current == current, self.core === core else { return }
            if let checkpoint {
              taskDraft?.writing = checkpoint
              if taskJournalFailed { throw VaultError.Unavailable }
            }
            try await Task.detached {
              try core.save(path: current.path, expected: expected, data: value)
            }.value
            guard self.current == current, self.core === core else { return }
            source = value
            saved = true
            updateState()
            return
          } catch VaultError.Conflict {
            let latest = try await Task.detached { try core.readText(path: current.path) }.value
            guard self.current == current, self.core === core else { return }
            source = latest
            if let draft = taskDraft, draft.line != nil {
              taskDraft = draft.reconciled(with: latest)
            }
            guard retry else { throw VaultError.Conflict }
            retry = false
          }
        }
      } catch {
        failedSave += 1
        self.error = text(key: (error as? VaultError) == .Conflict ? .conflict : .taskEditFailed)
      }
    }
  }

  var busy = false {
    didSet { if !busy && !flushing { endBackgroundTask() } }
  }
  var taskDeletion: TaskDeletion?
  var deleted: String?
  private var titleKey: String? {
    guard let activeID, let current else { return nil }
    return "newTitle:" + activeID + "/" + current.path
  }
  var newTitle: String? {
    didSet {
      if let titleKey { sessionDefaults?.set(newTitle, forKey: titleKey) }
    }
  }

  func shareURL(_ entry: Entry) -> URL? {
    guard !entry.folder, let root else { return nil }
    return root.appending(path: entry.path)
  }

  private(set) var waitingForCache = false

  private func apply(_ action: FileOperation, in core: MobileVault, catalog: MobileCatalog)
    async throws -> (String?, [String])
  {
    do {
      return try await Task.detached { try action.apply(to: core, catalog: catalog) }.value
    } catch VaultError.CacheBusy {
      guard self.catalog === catalog, self.core === core else { throw CancellationError() }
      waitingForCache = true
      defer { waitingForCache = false }
      if indexState != .loading { refreshIndex() }
      await indexing?.value
      guard self.catalog === catalog, self.core === core else { throw CancellationError() }
      return try await Task.detached { try action.apply(to: core, catalog: catalog) }.value
    }
  }

  private static func titleEntry(in tree: [Entry], original: String, target: String?) -> Entry? {
    tree.first { $0.path == original } ?? tree.first { $0.path == target }
  }

  private static func titleError(_ error: Error, target: String) -> String {
    if (error as? VaultError) == .Conflict { return text(key: .occupiedPath) + target }
    return text(key: .unavailable) + "\n" + target
  }

  func submitTitle() {
    guard !busy, let current, let value = newTitle else { return }
    if value == current.title || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      newTitle = nil
    } else if let leaf = childName(kind: .newNote, input: value) {
      perform(.rename(current, leaf))
    } else {
      newTitle = nil
      error = invalidNameText(name: value)
    }
  }

  func perform(_ action: FileOperation) {
    guard !busy, !readOnly, let core else {
      error = text(key: .unavailable)
      return
    }
    var titleWriter: Autosave?
    if case .rename(let file, let name) = action, newTitle != nil {
      if autosave == nil { startEditing(near: nil, missing: false) }
      guard let writer = autosave else { return }
      let target = file.parent.isEmpty ? name : file.parent + "/" + name
      guard target != file.path else {
        newTitle = nil
        return
      }
      do { try writer.beginRename(to: target) } catch {
        self.error = Self.titleError(error, target: target)
        return
      }
      newTitle = nil
      titleWriter = writer
    }
    busy = true
    cancelDownload()
    Task { @MainActor in
      var confirmed: String?
      var renameFailure: Error = VaultError.Unavailable
      defer {
        if let writer = titleWriter, let target = writer.renamingTo {
          folder?.titleRename.withLock { $0 = nil }
          let original = writer.initialPath
          let item = confirmed.flatMap { path in
            entries.first { $0.path == path }
              ?? fileTree(files: [path], folders: []).first { $0.path == path }
          } ?? Self.titleEntry(in: entries, original: original, target: target)
          if let item { current = item }
          if item?.path == original { error = Self.titleError(renameFailure, target: target) }
          writer.finishRename(at: item?.path ?? original)
        }
        busy = false
      }
      if let writer = titleWriter, let target = writer.renamingTo {
        await indexing?.value
        folder?.titleRename.withLock { $0 = (writer.initialPath, target) }
      }
      guard let catalog else {
        error = text(key: .unavailable)
        return
      }
      do {
        if let folder {
          let paths = try await Task.detached { try folder.dependencies(of: action) }.value
          guard await prepare(paths), self.core === core else { return }
        }
        let (path, failures) = try await apply(action, in: core, catalog: catalog)
        confirmed = path
        guard self.core === core else { return }
        updateState()
        if case .delete(let item) = action { deleted = item.title }
        if case .restore = action { deleted = nil }
        await updateRecovery(catalog)
        if !failures.isEmpty && relocationPaths.isEmpty {
          error = ([text(key: .partialFailure)] + failures).joined(separator: "\n")
        }
        let tree = try await Task.detached { try core.entries() }.value
        guard self.core === core else { return }
        entries = tree
        let child = tree.first { $0.path == path }
        switch action {
        case .create(let kind, _, _):
          if let child, child.canOpen { select(child, creating: kind == .newNote) }
          if let child, child.folder {
            expanded.insert(child.path)
            expanded.insert(child.parent)
          }
        case .duplicate, .restore:
          if let child, child.canOpen { select(child) }
        case .delete, .rename, .move:
          func rebase(_ path: String) -> String {
            switch action {
            case .rename(let old, _), .move(let old, _):
              if let child, path == old.path || path.hasPrefix(old.path + "/") {
                return child.path + path.dropFirst(old.path.count)
              }
            default: break
            }
            return path
          }
          let items = Dictionary(
            tree.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
          updateVisits { items[rebase($0.path)] }
          expanded = Set(expanded.map(rebase).filter { items[$0] != nil })
          guard titleWriter == nil, let current else { return }
          guard let item = items[rebase(current.path)], item.canOpen else {
            self.current = nil
            source = ""
            return
          }
          self.current = item
          select(item)
        }
      } catch {
        guard self.core === core, self.catalog === catalog else { return }
        await updateRecovery(catalog)
        if case .restore(let id) = action,
          let reason = undoOptions.first(where: { $0.id == id })?.obstacle
        {
          self.error = reason
          return
        }
        if (error as? VaultError) == .CannotRestore {
          self.error = text(key: .cannotRestore)
          return
        }
        if (error as? VaultError) == .CacheBusy {
          foreground()
          self.error = text(key: .stillLoading)
          return
        }
        if (error as? VaultError) == .Indexing {
          self.error = text(key: .stillLoading)
          return
        }
        if let remaining = try? await Task.detached(operation: { try core.entries() }).value,
          self.core === core
        {
          if case .delete(let entry) = action {
            let paths = Set(remaining.map(\.path))
            if entries.contains(where: {
              ($0.path == entry.path || $0.path.hasPrefix(entry.path + "/"))
                && !paths.contains($0.path)
            }) {
              deleted = entry.title
            }
          }
          entries = remaining
        }
        if titleWriter != nil {
          renameFailure = error
        } else {
          self.error = text(
            key: (error as? VaultError) == .UnlistedChildren ? .unlistedChildren : .unavailable)
        }
      }
    }
  }

}

protocol ConflictVersion: AnyObject {
  var url: URL { get }
  var isResolved: Bool { get set }
}

extension NSFileVersion: ConflictVersion {}

struct CloudItem: Sendable {
  var status: URLUbiquitousItemDownloadingStatus?
  var conflicts: Bool?
  var size: Int?
  var modified: Date?

  static func metadata(_ url: URL) throws -> CloudItem {
    let values = try url.resourceValues(forKeys: [
      .ubiquitousItemDownloadingStatusKey,
      .ubiquitousItemHasUnresolvedConflictsKey, .fileSizeKey, .contentModificationDateKey,
    ])
    return CloudItem(
      status: values.ubiquitousItemDownloadingStatus,
      conflicts: values.ubiquitousItemHasUnresolvedConflicts, size: values.fileSize,
      modified: values.contentModificationDate)
  }
}

final class Folder: DocumentProvider {
  struct Stage: Codable {
    let path: String
    let name: String
    let device: dev_t
    let inode: ino_t
    let birthSeconds: Int
    let birthNanoseconds: Int
    let bytes: Data
    private var reservation: Bool?

    init(reserving path: String, parent: URL) throws {
      let fd = open(parent.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
      guard fd >= 0 else { throw VaultError.Unavailable }
      defer { close(fd) }
      try self.init(path: path, name: ".datalith-" + UUID().uuidString, descriptor: fd, bytes: Data())
      reservation = true
    }

    private func matches(_ info: stat) -> Bool {
      info.st_dev == device && info.st_ino == inode
        && info.st_birthtimespec.tv_sec == birthSeconds && info.st_birthtimespec.tv_nsec == birthNanoseconds
    }

    func owns(_ info: stat, parent: URL) -> Bool {
      guard reservation == true else { return matches(info) }
      var directory = stat()
      // Only an empty file can predate the second checkpoint, which records its own inode.
      return UUID(uuidString: String(name.dropFirst(".datalith-".count))) != nil
        && info.st_size == 0 && lstat(parent.path, &directory) == 0 && matches(directory)
    }

    init(path: String, name: String, descriptor: Int32, bytes: Data) throws {
      var info = stat()
      guard fstat(descriptor, &info) == 0 else { throw VaultError.Unavailable }
      self.path = path
      self.name = name
      self.device = info.st_dev
      self.inode = info.st_ino
      self.birthSeconds = info.st_birthtimespec.tv_sec
      self.birthNanoseconds = info.st_birthtimespec.tv_nsec
      self.bytes = bytes
    }
  }

  let root: URL
  private let exclusiveRenaming: Bool?
  private let stageRecord: URL?

  private let localRoot = OSAllocatedUnfairLock<URL?>(initialState: nil)
  var isLocal: Bool { localRoot.withLock { $0 != nil } }
  let rootUbiquity: @Sendable (URL) throws -> Bool?
  private let itemMetadata: @Sendable (URL) throws -> CloudItem
  private let requestDownload: @Sendable (URL) throws -> Void

  private func cloud(_ item: URL) throws -> CloudItem {
    try isLocal ? CloudItem() : itemMetadata(item)
  }

  private func available(_ item: URL) throws -> Bool { try cloud(item).status != .notDownloaded }

  init(
    root: URL, stageRecord: URL? = nil, exclusiveRenaming: (URL) -> Bool? = Folder.volumeCapability,
    available: (@Sendable (URL) throws -> Bool)? = nil,
    rootUbiquity: (@Sendable (URL) throws -> Bool?)? = nil,
    cloud: (@Sendable (URL) throws -> CloudItem)? = nil,
    requestDownload: @escaping @Sendable (URL) throws -> Void = {
      try FileManager.default.startDownloadingUbiquitousItem(at: $0)
    }
  ) {
    self.rootUbiquity = rootUbiquity ?? { url in
      // An injected provider owns its availability and conflict checks.
      guard available == nil && cloud == nil else { return nil }
      // Local directories can omit the key. A failed resource query must still propagate.
      let values = try url.resourceValues(forKeys: [.isDirectoryKey, .isUbiquitousItemKey])
      return values.isUbiquitousItem ?? FileManager.default.isUbiquitousItem(at: url)
    }
    self.itemMetadata = { item in
      if let available, try !available(item) { return CloudItem(status: .notDownloaded) }
      return try cloud?(item) ?? CloudItem.metadata(item)
    }
    self.requestDownload = requestDownload
    self.root = root
    self.exclusiveRenaming = exclusiveRenaming(root)
    self.stageRecord = stageRecord
    refreshStorage()
    if let stageRecord { recoverStage(stageRecord) }
  }

  func refreshStorage() {
    // Require an existing directory on a local volume and reject redirectable links.
    var url = root.resolvingSymlinksInPath()
    url.removeAllCachedResourceValues()
    let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .volumeIsLocalKey])
    var original = root
    original.removeAllCachedResourceValues()
    let link = try? original.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink
    let confirmed = values?.isDirectory == true && link == false
      && values?.volumeIsLocal == true && (try? rootUbiquity(url)) == false
    let resolved = confirmed ? url : nil
    localRoot.withLock { $0 = resolved }
  }

  private func recoverStage(_ record: URL) {
    guard let contents = try? Data(contentsOf: record),
      let stage = try? JSONDecoder().decode(Stage.self, from: contents),
      stage.name.hasPrefix(".datalith-"), !stage.name.contains("/"),
      let parent = try? url(stage.path).deletingLastPathComponent()
    else { return }
    let file = parent.appending(component: stage.name)
    var error: NSError?
    NSFileCoordinator().coordinate(writingItemAt: file, options: .forDeleting, error: &error) {
      item in
      guard item.standardizedFileURL == file.standardizedFileURL,
        let metadata = try? item.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey]),
        metadata.isRegularFile == true, metadata.isSymbolicLink == false,
        (try? checkWritable(item)) != nil
      else { return }
      let fd = open(item.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_EXLOCK)
      guard fd >= 0 else { return }
      let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      defer { try? handle.close() }
      var info = stat()
      var final = stat()
      guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
        info.st_nlink == 1, stage.owns(info, parent: parent),
        info.st_size <= stage.bytes.count,
        let partial = try? handle.read(upToCount: stage.bytes.count + 1) ?? Data(),
        stage.bytes.starts(with: partial),
        lstat(item.path, &final) == 0, info.st_dev == final.st_dev, info.st_ino == final.st_ino,
        unlink(item.path) == 0
      else { return }
      try? FileManager.default.removeItem(at: record)
    }
  }

  private static func volumeCapability(_ root: URL) -> Bool? {
    try? root.resourceValues(forKeys: [.volumeSupportsExclusiveRenamingKey])
      .volumeSupportsExclusiveRenaming
  }
  deinit { root.stopAccessingSecurityScopedResource() }

  private func url(_ path: String) throws -> URL {
    let parts = path.components(separatedBy: "/")
    guard let leaf = parts.last,
      !parts.contains(where: {
        $0.isEmpty || $0.hasPrefix(".") || $0.contains("\0") || $0.contains("\\")
      })
    else { throw VaultError.Unavailable }
    var parent = root
    for part in parts.dropLast() {
      parent.append(component: part)
      let info = try parent.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
      guard info.isDirectory == true, info.isSymbolicLink == false else {
        throw VaultError.Unavailable
      }
    }
    // A missing leaf can retain /private even when the existing root resolves without it.
    let base = root.resolvingSymlinksInPath().path
    let resolved = parent.resolvingSymlinksInPath().path
    guard resolved == base || resolved.hasPrefix(base + "/") else { throw VaultError.Unavailable }
    let item = parent.appending(component: leaf)
    var info = stat()
    if lstat(item.path, &info) == 0 {
      guard info.st_mode & S_IFMT != S_IFLNK else { throw VaultError.Unavailable }
    } else if errno != ENOENT {
      throw VaultError.Unavailable
    }
    return item
  }

  private func coordinatedRead<T>(_ item: URL, access: (URL) throws -> T) throws -> T {
    var coordination: NSError?
    var result: Result<T, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      readingItemAt: item, options: .withoutChanges, error: &coordination
    ) { url in
      result = Result { try access(url) }
    }
    if let coordination { throw coordination }
    return try result.get()
  }

  private static func unresolved(_ url: URL) throws -> [ConflictVersion] {
    let metadata = try url.resourceValues(forKeys: [.ubiquitousItemHasUnresolvedConflictsKey])
    guard metadata.ubiquitousItemHasUnresolvedConflicts == true else { return [] }
    return NSFileVersion.unresolvedConflictVersionsOfItem(at: url) ?? []
  }

  func preserveVersions(
    in session: MobileVault, paths: [String],
    versions: (URL) throws -> [ConflictVersion] = Folder.unresolved
  ) -> (copies: [String], failed: [String]) {
    var copies = [String]()
    var failed = [String]()
    for path in paths {
      do {
        let conflicts = try versions(url(path))
        for version in conflicts where !version.isResolved {
          do {
            let data = try coordinatedRead(version.url) { try Data(contentsOf: $0) }
            copies.append(try session.saveCopyBytes(path: path, data: data))
            version.isResolved = true
          } catch { failed.append(path) }
        }
      } catch { failed.append(path) }
    }
    return (copies, failed)
  }

  private func document(_ item: URL, path: String, localFolder: Bool) -> DocumentInfo {
    let metadata = localFolder ? CloudItem() : try? itemMetadata(item)
    let local = metadata != nil && metadata?.status != .notDownloaded
    var entry = DocumentInfo(
      path: path, folder: false, available: local, canRecreate: exclusiveRenaming)
    if let metadata, let status = metadata.status {
      if status == .downloaded { try? requestDownload(item) }
      if status == .current, metadata.conflicts == false,
        let size = metadata.size, size >= 0, let modified = metadata.modified,
        (1...9_223_372_035).contains(modified.timeIntervalSince1970)
      {
        entry.sizeBytes = UInt64(size)
        entry.modifiedNs = Int64(modified.timeIntervalSince1970 * 1_000_000_000)
        entry.weakMetadata = true
      }
      return entry
    }
    // The generation covers in-place changes. It is only meaningful on the same volume and inode.
    var info = stat()
    guard local, localFolder || !FileManager.default.isUbiquitousItem(at: item),
      let values = try? item.resourceValues(forKeys: [.generationIdentifierKey, .volumeIsLocalKey]),
      values.volumeIsLocal == true,
      let generation = values.generationIdentifier as? Data, !generation.isEmpty,
      lstat(item.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_size >= 0,
      (1..<Int64.max / 1_000_000_000).contains(Int64(info.st_mtimespec.tv_sec))
    else { return entry }
    entry.sizeBytes = UInt64(info.st_size)
    entry.modifiedNs =
      Int64(info.st_mtimespec.tv_sec) * 1_000_000_000 + Int64(info.st_mtimespec.tv_nsec)
    entry.revision =
      "\(info.st_dev):\(info.st_ino):\(info.st_ctimespec.tv_sec):\(info.st_ctimespec.tv_nsec):"
      + generation.base64EncodedString()
    return entry
  }

  func list() throws -> [DocumentInfo] {
    try coordinatedRead(root) { root in
      var entries: [DocumentInfo] = []
      let localFolder = localRoot.withLock { $0 } == root.resolvingSymlinksInPath()
      var keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .isRegularFileKey, .isHiddenKey]
      if !localFolder { keys.insert(.ubiquitousItemDownloadingStatusKey) }
      func visit(_ dir: URL, prefix: String) throws {
        for child in try FileManager.default.contentsOfDirectory(
          at: dir, includingPropertiesForKeys: Array(keys), options: [])
        {
          let info = try child.resourceValues(forKeys: keys)
          let path = prefix + child.lastPathComponent
          if child.lastPathComponent.hasPrefix(".") {
            entries.append(DocumentInfo(path: path, folder: info.isDirectory == true))
            continue
          }
          if info.isHidden == true || info.isSymbolicLink == true
            || (info.isRegularFile != true && info.isDirectory != true)
          {
            entries.append(DocumentInfo(path: prefix + ".unlisted", folder: false))
            continue
          }
          if info.isDirectory == true {
            entries.append(DocumentInfo(path: path, folder: true, canRecreate: exclusiveRenaming))
            try visit(child, prefix: path + "/")
          } else if info.isRegularFile == true {
            entries.append(document(child, path: path, localFolder: localFolder))
          }
        }
      }
      try visit(root, prefix: "")
      return entries
    }
  }

  func needsDownload(_ path: String) throws -> Bool {
    try !available(url(path))
  }

  func download(_ path: String) async throws {
    try requestDownload(url(path))
    while try needsDownload(path) {
      let status = try url(path).resourceValues(forKeys: [.ubiquitousItemDownloadingErrorKey])
      if let error = status.ubiquitousItemDownloadingError { throw error }
      try await Task.sleep(for: .milliseconds(250))
    }
  }

  func stale(_ path: String) throws -> Bool {
    try cloud(url(path)).status == .downloaded
  }

  func dependencies(of action: FileOperation) throws -> [String] {
    let entry: Entry
    switch action {
    case .move(let file, _), .rename(let file, _), .delete(let file), .duplicate(let file):
      entry = file
    case .create, .restore: return []
    }
    guard entry.folder else { return [entry.path] }
    return try list().compactMap { item in
      guard !item.folder, item.path.hasPrefix(entry.path + "/"),
        !item.path.split(separator: "/").contains(where: { $0.hasPrefix(".") })
      else { return nil }
      return item.path
    }
  }

  func requiresDownload(_ path: String) async throws -> Bool {
    guard let status = try cloud(url(path)).status else { return false }
    return status != .current
  }

  func waitForCurrent(_ path: String, timeout: Duration? = nil) async throws {
    guard try await requiresDownload(path) else { return }
    try requestDownload(url(path))
    let start = ContinuousClock.now
    while try cloud(url(path)).status != .current {
      if let timeout, ContinuousClock.now - start >= timeout { throw VaultError.Unavailable }
      let values = try url(path).resourceValues(forKeys: [.ubiquitousItemDownloadingErrorKey])
      if let error = values.ubiquitousItemDownloadingError { throw error }
      try await Task.sleep(for: .milliseconds(250))
    }
  }

  private func checkWritable(_ item: URL) throws {
    let metadata = try itemMetadata(item)
    if let status = metadata.status, status != .current {
      throw VaultError.Unavailable
    }
    if metadata.conflicts == true { throw VaultError.Conflict }
  }

  func read(path: String) throws -> Data {
    let item = try url(path)
    let metadata = try cloud(item)
    guard metadata.status != .notDownloaded else { throw VaultError.Unavailable }
    if metadata.status == .downloaded {
      // Coordinating a read can wait for iCloud. The stale snapshot is for display only.
      let fd = open(item.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
      guard fd >= 0 else { throw VaultError.Unavailable }
      let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      defer { try? handle.close() }
      return try handle.readToEnd() ?? Data()
    }
    return try coordinatedRead(item) { try Data(contentsOf: $0) }
  }

  func write(path: String, expected: Data, data: Data) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      writingItemAt: try url(path), options: .forReplacing,
      error: &coordination
    ) { item in
      result = Result {
        try checkWritable(item)
        guard try Data(contentsOf: item) == expected else { throw VaultError.Conflict }
        try data.write(to: item, options: .atomic)
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  func create(path: String, folder: Bool, data: Data) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(writingItemAt: try url(path), options: [], error: &coordination)
    { item in
      result = Result { try publish(item, path: path, folder: folder, data: data) }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  // URL.path can decompose accents. Keep the requested bytes for new directory entries.
  private func destination(_ item: URL, path: String) throws -> String {
    guard let leaf = path.split(separator: "/").last, item.lastPathComponent == leaf else {
      throw VaultError.Conflict
    }
    return item.deletingLastPathComponent().path + "/" + leaf
  }

  private func publish(_ item: URL, path: String, folder: Bool, data: Data) throws {
    let target = try destination(item, path: path)
    if folder {
      guard mkdir(target, 0o755) == 0 else {
        throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
      }
    } else {
      // Publish only complete bytes. A killed writer can leave a hidden staging file,
      // but never a partial document occupying the name required by Undo.
      let parent = item.deletingLastPathComponent()
      let reservation = try Stage(reserving: path, parent: parent)
      let staged = parent.appending(component: reservation.name).path
      if let stageRecord {
        try JSONEncoder().encode(reservation).write(to: stageRecord, options: .atomic)
      }
      let descriptor = open(staged, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_EXLOCK | O_NONBLOCK, 0o600)
      guard descriptor >= 0 else {
        if let stageRecord { try? FileManager.default.removeItem(at: stageRecord) }
        throw VaultError.Unavailable
      }
      let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
      var published = false
      defer { try? handle.close() }
      defer {
        if published || unlink(staged) == 0, let stageRecord {
          try? FileManager.default.removeItem(at: stageRecord)
        }
      }
      if let stageRecord {
        let stage = try Stage(
          path: path, name: (staged as NSString).lastPathComponent,
          descriptor: descriptor, bytes: data)
        try JSONEncoder().encode(stage).write(to: stageRecord, options: .atomic)
      }
      try handle.write(contentsOf: data)
      try handle.synchronize()
      guard renamex_np(staged, target, UInt32(RENAME_EXCL)) == 0 else {
        throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
      }
      published = true
    }
  }

  let titleRename = OSAllocatedUnfairLock<(String, String)?>(initialState: nil)

  func rename(from: String, to: String) throws {
    // Refuse the numbered sibling the catalog normally chooses on collision.
    // Case-only changes go through a temporary name managed by the catalog.
    if let (original, target) = titleRename.withLock({ $0 }), from == original, to != target,
      original.caseInsensitiveCompare(target) != .orderedSame
    {
      throw VaultError.Conflict
    }
    let coordinator = NSFileCoordinator()
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    coordinator.coordinate(
      writingItemAt: try url(from), options: .forMoving,
      writingItemAt: try url(to), options: [], error: &coordination
    ) { source, destination in
      result = Result {
        try checkWritable(source)
        let target = try self.destination(destination, path: to)
        coordinator.item(at: source, willMoveTo: destination)
        guard renamex_np(source.path, target, UInt32(RENAME_EXCL)) == 0 else {
          throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
        }
        coordinator.item(at: source, didMoveTo: destination)
      }
    }
    if let coordination { throw coordination }
    try result.get()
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
          try checkWritable(item)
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
