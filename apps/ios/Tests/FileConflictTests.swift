import Foundation
import Testing

@testable import DatalithDuo

@Test func aConflictWaitsForVerifiedBytesAndOnlyResolvesTheChosenVersion() throws {
  let here = Data("Here".utf8)
  let other = Data("Other".utf8)
  var disk = here
  var pending = [1, 2]
  let first = FileConflict(version: 1, current: here, other: other)
  func replace(_ write: (Data) throws -> Void) throws {
    try first.resolve(replacing: true, unresolved: pending, read: { disk }, write: write,
      markResolved: { selected in pending.removeAll { $0 == selected } })
  }

  #expect(throws: VaultError.Unavailable) { try replace { _ in throw VaultError.Unavailable } }
  #expect(throws: VaultError.Unavailable) {
    try replace { bytes in disk = bytes == other ? Data("Truncated".utf8) : bytes }
  }
  #expect(disk == here && pending == [1, 2])

  disk = Data("Later".utf8)
  #expect(throws: VaultError.Conflict) { try replace { disk = $0 } }
  #expect(disk == Data("Later".utf8) && pending == [1, 2])
  #expect(!first.matches(draft: "Still writing"))

  disk = here
  try replace { disk = $0 }
  #expect(disk == other && pending == [2])
  let second = FileConflict(version: 2, current: disk, other: other)
  try second.resolve(replacing: false, unresolved: pending, read: { disk },
    write: { _ in Issue.record("Identical versions must not be written again") },
    markResolved: { selected in pending.removeAll { $0 == selected } })
  #expect(pending.isEmpty)
}

@Test func conflictPassagesReachTheFirstDifferenceAfterALongSharedStart() {
  let start = String(repeating: "Same paragraph\n", count: 100)
  let end = "\nNext\nAnother\nLast"
  let pair = FileConflict(version: 1, current: Data((start + "🍐" + end).utf8),
    other: Data((start + "🍎" + end).utf8))
  let (current, other) = pair.passages
  #expect(current == "…🍐\nNext\nAnother…")
  #expect(other == "…🍎\nNext\nAnother…")
}

@Test func aNewConflictCanReuseThePreviousIdentifier() {
  var choices = ConflictChoices<Int>()
  let first = FileConflict(version: 3, current: Data([1]), other: Data([2]), modified: .now)
  choices.resolved(first)
  #expect(choices.next(in: [first], presenting: nil) == nil)
  var later = FileConflict(version: 3, current: first.current, other: Data([4]), modified: first.modified)
  #expect(choices.next(in: [first, later], presenting: nil)?.other == later.other)
  later = first
  later.modified = first.modified?.addingTimeInterval(1)
  #expect(choices.next(in: [later], presenting: nil)?.modified == later.modified)
  later.modified = nil
  choices.resolved(later)
  #expect(choices.next(in: [later], presenting: nil) != nil)
}

@Test func aVersionCanDisappearBeforeOrAfterInspection() {
  let pair = FileConflict(version: 3, current: Data([1]), other: Data([2]), modified: .now)
  for inspectFirst in [false, true] {
    var choices = ConflictChoices<Int>()
    choices.resolved(pair)
    if inspectFirst { #expect(choices.next(in: [pair], presenting: nil) == nil) }
    choices.lost(pair.version)
    #expect(choices.next(in: [pair], presenting: nil) != nil)
    #expect(choices.next(in: [], presenting: pair) == nil)
    choices.resolved(pair)
    #expect(choices.next(in: [], presenting: nil) == nil)
    #expect(choices.next(in: [pair], presenting: nil) != nil)
  }
}

@Test func gainArrivesBeforeTheConflictIsListed() async throws {
  var reads = 0
  let pending = try await VersionObserver.Event.gain.pending { () -> [Int] in
    reads += 1
    return reads == 1 ? [] : [3]
  }
  #expect(pending == [3])
  #expect(reads == 2)
}

@MainActor @Test func aChangeReloadsTheReaderInPlaceButNeverReplacesWriting() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Sky.md")
  try Data("Clouds".utf8).write(to: file)
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Sky.md"])
  var tabs = NoteTabs()
  tabs.open(try OpenDocument(entry: entry, folder: folder), for: .open(entry))
  let place = ReadingPlace.offset(74)
  tabs.save(place)
  let reader = ReaderNavigation(tabs: tabs)
  let event = VersionObserver.Event.change
  async let check = event.inspect(entry, in: folder, reader: reader) { false }
  try await Task.sleep(for: .milliseconds(80))
  try Data("Sun".utf8).write(to: file, options: .atomic)
  _ = try await check
  #expect(reader.document?.source?.text == "Sun")
  #expect(reader.tabs.current.place == place)
  try Data("Rain".utf8).write(to: file, options: .atomic)
  _ = try await event.inspect(entry, in: folder, reader: reader) { true }
  #expect(reader.document?.source?.text == "Sun")
}

@MainActor @Test func changesReloadTaskAndBaseTabsWithoutReplacingTheirState() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let examples = [
    ("Garden.todotxt", "Sow +Garden\n", "Water +Garden\nSow +Garden\n"),
    ("Plants.base", "views:\n  - type: table\n    name: Seeds\n", "views:\n  - type: table\n    name: Seeds\n    limit: 3\n")
  ]
  for (path, initial, _) in examples { try Data(initial.utf8).write(to: root.appending(path: path)) }
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  for (path, initial, changed) in examples {
    let entry = try #require(folder.files[path])
    var tabs = NoteTabs()
    tabs.open(try OpenDocument(entry: entry, folder: folder), for: .open(entry))
    let reader = ReaderNavigation(tabs: tabs)
    let id = reader.tabs.current.id
    let place = reader.tabs.current.base
    place.select("Seeds")
    place.load(columns: ["file.name", "file.folder"])
    place.settings.wrappedValue.filters[1] = "Garden"
    place.scrollY(74)
    place.settings.wrappedValue.query = "Sow"
    try Data(changed.utf8).write(to: root.appending(path: path), options: .atomic)
    _ = try await VersionObserver.Event.change.inspect(entry, in: folder, reader: reader) { false }
    guard case .text(let current) = reader.document?.content else { Issue.record("Missing content"); return }
    #expect(current == changed)
    #expect(reader.tabs.current.id == id)
    reader.tabs.current.base.load(columns: ["file.folder", "file.name"])
    #expect(reader.tabs.current.base.name == "Seeds")
    #expect(reader.tabs.current.base.options.filters == [0: "Garden"])
    #expect(reader.tabs.current.base.vertical == 74)
    #expect(reader.tabs.current.base.options.query == "Sow")
    if entry.icon == "todo" {
      let filters = TaskFilters(project: "+Garden")
      let first = try #require(filters.list(initial, collapsed: [], query: "", doneLast: false).rows.first)
      var draft = NewTask(editing: first, source: initial)
      draft.text = "Sow basil"
      let writes = TaskWrites()
      let id = writes.id(for: first.line)
      writes.refresh(from: initial, to: current)
      let moved = try #require(draft.target?.fields()?.line(in: current))
      #expect(moved == 1)
      #expect(writes.id(for: moved) == id)
      #expect(draft.editedFields()?.apply(to: current) == "Water +Garden\nSow basil +Garden\n")
    }
  }
}

@Test func aFileChangeLeavesTheSameTreeAsAFullListing() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: root) }
  for path in ["Work/A.md", "Work/B.md", "Work/Deep/C.md", "Work/Gone/E.md", "Other/D.md", "Guide.md"] {
    let file = root.appending(path: path)
    try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("[[Dawn]]".utf8).write(to: file)
  }
  var folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  while folder.catalog.state() == .loading { try await Task.sleep(for: .milliseconds(20)) }
  func apply(_ change: FileChange) throws -> FileChange.Result {
    let result = try change.execute(in: folder, opened: ["Guide.md"])
    folder = result.folder
    try folder.refresh()
    #expect(result.folder.children == folder.children)
    #expect(result.folder.files == folder.files)
    #expect(result.documents["Guide.md"] != nil)
    return result
  }
  func entry(_ path: String) throws -> Entry {
    try #require(folder.children.values.joined().first { $0.path == path })
  }
  // Another app removes items just before their folder changes.
  try FileManager.default.removeItem(at: root.appending(path: "Work/B.md"))
  _ = try apply(.rename(entry("Work"), "Studio"))
  try FileManager.default.removeItem(at: root.appending(path: "Studio/Gone"))
  _ = try apply(.rename(entry("Studio/A.md"), "Ash"))
  _ = try apply(.move(entry("Studio"), "Other"))
  _ = try apply(.duplicate(entry("Other/Studio")))
  _ = try apply(.create("Other/Studio/Deep", .newFolder, "Empty"))
  let deleted = try apply(.delete(entry("Other/Studio")))
  _ = try apply(.undo(#require(deleted.undo)))
  _ = try apply(.rename(entry("Other/D.md"), "Dawn"))
  #expect(linkPath(files: Array(folder.files.keys), current: "Guide.md", target: "Dawn") == "Other/Dawn.md")
}

@MainActor @Test func aFileMarkedByTheSystemDoesNotRereadTheVault() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Été.md")
  let date = Date(timeIntervalSince1970: 1_700_000_000)
  @Sendable func write(_ text: String) throws {
    try Data(text.utf8).write(to: file)
    try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: file.path)
  }
  try write("Birch")
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  while folder.catalog.state() == .loading { try await Task.sleep(for: .milliseconds(20)) }
  let directory = FolderIndex(folder)
  let observer = Task { await directory.observe(ReaderNavigation()) { nil } }
  defer { observer.cancel() }
  try await Task.sleep(for: .milliseconds(200))
  func passes(_ change: @escaping @Sendable () throws -> Void) async throws -> Bool {
    let before = folder.catalog.searchRevision()
    try await Task.detached {
      var failure: NSError?
      var result = Result<Void, Error> {}
      NSFileCoordinator().coordinate(writingItemAt: file, options: [], error: &failure) { _ in result = Result { try change() } }
      if let failure { throw failure }
      try result.get()
    }.value
    try await Task.sleep(for: .seconds(2))
    return folder.catalog.searchRevision() != before
  }
  // Marking a file changes its status date only.
  #expect(try await !passes { try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path) })
  // Another app can keep both the size and the date.
  #expect(try await passes { try write("Maple") })
  #expect(try folder.catalog.search(query: "Maple").count == 1)
  #expect(try await passes { try FileManager.default.removeItem(at: file) })
  #expect(directory.current.files.isEmpty)
}

@Test func quickCreationKeepsTheParentAndKindAndRejectsBadNames() {
  for kind in [TextKey.newFolder, .newNote, .newBase, .newTasks] {
    let prompt = FileNamePrompt.create("Garden", kind)
    #expect(prompt.change("") == nil)
    #expect(prompt.change("../Plants") == nil)
    guard case let .create(parent, selected, name) = prompt.change("Plants") else {
      Issue.record("Missing creation for \(kind)")
      continue
    }
    #expect(parent == "Garden")
    #expect(selected == kind)
    #expect(name == "Plants")
  }
}
