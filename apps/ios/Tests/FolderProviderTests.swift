import Foundation
import Synchronization
import Testing

@testable import DatalithDuo

@Test func pollingSeesChangesToAnEnumeratedFile() async throws {
  try await Task.detached {
    let manager = FileManager.default
    let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
    try manager.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: root) }
    let path = root.appending(path: "Note.md")
    try Data([1]).write(to: path)
    let keys: Set<URLResourceKey> = [.fileSizeKey]
    let files = manager.enumerator(at: root, includingPropertiesForKeys: Array(keys))
    let file = try #require(files?.nextObject() as? URL)
    let before = try file.resourceValues(forKeys: keys)
    try #require(before.fileSize == 1)
    try Data([1, 2]).write(to: path)
    #expect(try FolderProvider.refreshedValues(for: file, keys: keys).fileSize == 2)
  }.value
}

@Test func savingDoesNotReplaceAnExternalChange() throws {
  let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  let original = Data("First version".utf8)
  let other = Data("Changed elsewhere".utf8)
  try provider.create(path: "Note.md", folder: false, data: original)
  try other.write(to: root.appending(path: "Note.md"), options: .atomic)
  #expect(throws: VaultError.Conflict) {
    try provider.write(path: "Note.md", expected: original, data: Data("Local draft".utf8))
  }
  #expect(try provider.read(path: "Note.md") == other)
}

@Test func aSavedFolderCanMoveButMustNotOpenInTheTrash() throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let folder = root.appending(path: "Plants")
  let moved = root.appending(path: "Garden")
  let trash = root.appending(path: ".Trash")
  try manager.createDirectory(at: folder, withIntermediateDirectories: true)
  defer { try? manager.removeItem(at: root) }
  let saved = try SavedFolder(folder, cloud: false)
  try manager.moveItem(at: folder, to: moved)
  #expect(try saved.resolve().lastPathComponent == "Garden")
  try manager.createDirectory(at: trash, withIntermediateDirectories: false)
  try manager.moveItem(at: moved, to: trash.appending(path: "Garden"))
  #expect(throws: CocoaError.self) { try saved.resolve() }
}

@Test func recentlyDeletedFoldersAreRejectedFromFilesAndRecents() throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  defer { try? manager.removeItem(at: root) }
  for directory in [".Trash", ".Trashes/501"] {
    let folder = root.appending(path: directory).appending(path: "Garden")
    try manager.createDirectory(at: folder, withIntermediateDirectories: true)
    #expect(SavedFolder.isTrashed(folder))
    let saved = try SavedFolder(folder, cloud: false)
    do {
      _ = try saved.resolve()
      Issue.record("A deleted folder was reopened")
    } catch {
      #expect(SavedFolder.recovery(for: error) == SavedFolder.restoreMessage)
    }
  }
  #expect(!SavedFolder.isTrashed(root.appending(path: ".Trashcan/Garden")))
  #expect(SavedFolder.recovery(for: CocoaError(.fileReadNoPermission)) == nil)
}

@MainActor @Test func editsAfterConflictSurviveWithoutOverwritingTheOtherVersion() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Fruit.md")
  try "Other".write(to: file, atomically: true, encoding: .utf8)
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Fruit.md"])
  let stored = FileDraft<StoredText>(folder, entry)
  defer { stored.clear() }
  let note = NoteDraft(entry: entry, source: "Original", cursor: 0, folder: folder)
  note.edited("Mine")
  note.flush()
  for _ in 0..<100 where note.error == nil { try await Task.sleep(for: .milliseconds(20)) }
  try #require(note.error == .Conflict)
  note.edited("Mine too")
  note.flush()
  #expect(stored.read()?.text == "Mine too")
  #expect(try String(contentsOf: file, encoding: .utf8) == "Other")
  let restored = NoteDraft(entry: entry, source: "Other", cursor: 0, folder: folder)
  #expect(restored.source == "Mine too")
  #expect(restored.error == .Conflict)
}

@MainActor @Test func downloadReportsProgressBeforeTheLastFile() async throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try manager.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? manager.removeItem(at: root) }
  for name in ["First.md", "Second.md"] { try Data([1]).write(to: root.appending(path: name)) }
  // Both are unavailable at listing. One finishes on each of the next two checks.
  let checks = Mutex<[String: Int]>([:])
  let provider = try FolderProvider(root: root) { file, _ in
    let name = file.lastPathComponent
    return checks.withLock { counts in
      counts[name, default: 0] += 1
      return counts[name, default: 0] <= (name == "First.md" ? 1 : 2)
    }
  }
  let total = try provider.list().count
  let queue = CloudDownloads(paths: provider.unavailableFiles, total: total, batch: provider.downloads)
  var updates = [(queue.done, queue.total)]
  queue.start()
  defer { queue.cancel() }
  for _ in 0..<100 where queue.running {
    try await Task.sleep(for: .milliseconds(20))
    updates.append((queue.done, queue.total))
  }
  #expect(updates.first?.0 == 0)
  #expect(updates.contains { $0 == (1, 2) })
  #expect(updates.last?.0 == 2 && updates.last?.1 == 2)
}

// Hold an actual coordinated read longer than the catalog's two-second batch timeout.
private final class SlowNote: NSObject, NSFilePresenter {
  let presentedItemURL: URL?
  let presentedItemOperationQueue = OperationQueue()
  private var delayed = false
  init(_ file: URL) {
    presentedItemURL = file
    presentedItemOperationQueue.maxConcurrentOperationCount = 1
  }

  func relinquishPresentedItem(toReader reader: @escaping @Sendable ((@Sendable () -> Void)?) -> Void) {
    if !delayed {
      delayed = true
      Thread.sleep(forTimeInterval: 2.7)
    }
    reader(nil)
  }
}

@Test func coordinatedReadFinishesBeforeSearchIsDeclaredComplete() async throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try manager.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? manager.removeItem(at: root) }
  let file = root.appending(path: "Slow.md")
  try Data("Wintermarker".utf8).write(to: file)
  let presenter = SlowNote(file)
  NSFileCoordinator.addFilePresenter(presenter)
  defer { NSFileCoordinator.removeFilePresenter(presenter) }
  let provider = try FolderProvider(root: root)
  let folder = try await OpenFolder(root: root, provider: provider)
  try await folder.prepareSearch()
  #expect(folder.catalog.skippedFiles().isEmpty)
  #expect(try folder.catalog.search(query: "Wintermarker").count == 1)
}

@Test func unreadableFolderIsReportedBySearch() async throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let denied = root.appending(path: "Offline")
  try manager.createDirectory(at: denied, withIntermediateDirectories: true)
  defer {
    try? manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: denied.path)
    try? manager.removeItem(at: root)
  }
  try Data("Available".utf8).write(to: root.appending(path: "Garden.md"))
  try Data("Wintermarker".utf8).write(to: denied.appending(path: "Seeds.md"))
  try manager.setAttributes([.posixPermissions: 0o000], ofItemAtPath: denied.path)
  try #require(throws: (any Error).self) { try manager.contentsOfDirectory(atPath: denied.path) }
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  try await folder.prepareSearch()
  #expect(folder.files["Garden.md"] != nil)
  #expect(folder.files["Offline/Seeds.md"] == nil)
  #expect(try folder.catalog.search(query: "Available").count == 1)
  #expect(folder.searchIncomplete)
  try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: denied.path)
  try await folder.prepareSearch()
  #expect(!folder.searchIncomplete)
  #expect(try folder.catalog.search(query: "Wintermarker").count == 1)
}

@MainActor @Test func activeFolderReceivesCoordinatedChanges() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let directory = FolderIndex(folder)
  let outside = try FolderProvider(root: root)
  let navigation = ReaderNavigation()
  let observer = Task { await directory.observe(navigation) { nil } }
  defer { observer.cancel() }
  try await Task.sleep(for: .milliseconds(100))
  try await Task.detached {
    try outside.create(path: "New.md", folder: false, data: Data("Wintermarker".utf8))
  }.value
  for _ in 0..<100 where directory.current.files["New.md"] == nil {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(directory.current.files["New.md"] != nil)
  #expect(try folder.catalog.search(query: "Wintermarker").count == 1)
  try await Task.detached { try outside.rename(from: "New.md", to: "Moved.md") }.value
  for _ in 0..<100 where directory.current.files["Moved.md"] == nil {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(directory.current.files["New.md"] == nil)
  #expect(directory.current.files["Moved.md"] != nil)
  try await Task.detached { try outside.delete(path: "Moved.md", expected: Data("Wintermarker".utf8)) }.value
  for _ in 0..<100 where directory.current.files["Moved.md"] != nil {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(directory.current.files["Moved.md"] == nil)
  #expect(try folder.catalog.search(query: "Wintermarker").isEmpty)
}

@MainActor @Test func editingStartsFromTheNewFileAndKeepsAStoredDraft() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Trees.md")
  try Data("Birch".utf8).write(to: file)
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Trees.md"])
  let doc = try OpenDocument(entry: entry, folder: folder)
  try Data("Oak".utf8).write(to: file, options: .atomic)
  let draft = try #require(await doc.beginEditing(in: folder, cursor: 5))
  #expect(draft.source == "Oak")
  #expect(draft.cursor == 3)
  let stored = FileDraft<StoredText>(folder, entry)
  defer { stored.clear() }
  stored.save(StoredText(original: "Birch", text: "Draft"))
  let restored = try #require(await doc.beginEditing(in: folder, cursor: 0))
  #expect(restored.source == "Draft")
  #expect(restored.error == .Conflict)
}

@Test func filesWithSizeAndDateOfferWeakMetadata() throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try manager.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? manager.removeItem(at: root) }
  try Data("Sow".utf8).write(to: root.appending(path: "Garden.md"))
  let provider = try FolderProvider(root: root)
  let file = try #require(provider.list().first { $0.path == "Garden.md" })
  try #require(file.sizeBytes == 3 && file.modifiedNs != nil)
  #expect(file.weakMetadata)
}

@MainActor @Test func searchPicksUpADownloadWithoutAnotherFolderChange() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let path = "Signal blue.md"
  try Data("Sailboat".utf8).write(to: root.appending(path: path))
  let pending = Mutex(true)
  let provider = try FolderProvider(root: root) { _, _ in pending.withLock { $0 } }
  let folder = try await OpenFolder(root: root, provider: provider)
  var results: [[String]] = []
  try await folder.searchUpdates(retry: true) {
    results.append(try folder.catalog.search(query: "Sailboat").map { $0.item.path })
    if results.count == 1 {
      #expect(folder.files[path] != nil)
      #expect(folder.catalog.skippedFiles() == [path])
      #expect(folder.searchIncomplete)
      pending.withLock { $0 = false }
    }
  }
  #expect(results == [[], [path]])
  #expect(!folder.searchIncomplete)
}

@Test func materializedFilesSkipDownloadStatusDuringOpen() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  for name in ["Tree.md", "Field.md", "List.todotxt"] {
    try Data("Expedition".utf8).write(to: root.appending(path: name))
  }
  let requests = Mutex(0)
  let provider = try FolderProvider(root: root) { file, values in
    try FolderProvider.needsDownload(file, values) { url in
      requests.withLock { $0 += 1 }
      return try FolderProvider.downloadStatus(url)
    }
  }
  let folder = try await OpenFolder(root: root, provider: provider, streamDownloads: true)
  #expect(folder.downloads == nil)
  try await folder.prepareSearch()
  #expect(try folder.catalog.search(query: "Expedition").count == 3)
  #expect(!folder.searchIncomplete)
  #expect(requests.withLock { $0 } == 0)
}

@MainActor @Test func openingRefreshingAndEditingABaseEachListTheFolderOnce() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let original = "views: []\n"
  try Data(original.utf8).write(to: root.appending(path: "Library.base"))
  try Data("Oak".utf8).write(to: root.appending(path: "Marker.md"))
  // Each provider listing visits the untouched marker exactly once.
  let visits = Mutex(0)
  let provider = try FolderProvider(root: root) { file, _ in
    if file.lastPathComponent == "Marker.md" { visits.withLock { $0 += 1 } }
    return false
  }
  let folder = try await OpenFolder(root: root, provider: provider)
  try await folder.prepareSearch()
  #expect(visits.withLock { $0 } == 1)
  let directory = FolderIndex(folder)
  try Data().write(to: root.appending(path: "New.md"))
  directory.refresh(ReaderNavigation(), excluding: nil)
  for _ in 0..<100 where directory.current.revision == folder.revision {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(directory.current.files["New.md"] != nil)
  #expect(visits.withLock { $0 } == 2)
  let base = try #require(directory.current.files["Library.base"])
  try FileManager.default.removeItem(at: root.appending(path: "New.md"))
  let result = try BaseChange.definition(base, original, "# Library\n" + original).apply(directory.current, opened: [])
  #expect(result.folder.files["New.md"] == nil)
  #expect(visits.withLock { $0 } == 3)
}

@Test func editingPreservesTheUTF8ByteOrderMark() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  let original = Data([0xEF, 0xBB, 0xBF]) + Data("Forest\r\n".utf8)
  try provider.create(path: "Tree.md", folder: false, data: original)
  let vault = MobileVault(provider: provider, readOnly: false)
  let text = try await provider.latestText("Tree.md")
  try vault.save(path: "Tree.md", expected: text, data: text + "Oak")
  let saved = try provider.read(path: "Tree.md")
  try #require(saved == original + Data("Oak".utf8))
}

@Test func savingAfterACopyStillReportsAnExternalChange() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  let vault = MobileVault(provider: provider, readOnly: false)
  try provider.create(path: "Tree.md", folder: false, data: Data("Changed elsewhere".utf8))
  let writer = DraftWriter(vault: vault, path: "Tree.md", original: "Original")
  let copy = try await writer.copy("Oak")
  try await #require(throws: VaultError.Conflict) { try await writer.save("Oak and pine", revision: 1) }
  #expect(try vault.readText(path: "Tree.md") == "Changed elsewhere")
  #expect(try vault.readText(path: copy) == "Oak")
}

@MainActor @Test func searchDuringFinalRefresh() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let manager = FileManager.default
  try manager.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? manager.removeItem(at: root) }
  let listing = AsyncStream<Void>.makeStream()
  let resume = DispatchSemaphore(value: 0)
  let provider = try FolderProvider(root: root) { _, _ in
    listing.continuation.yield()
    _ = resume.wait(timeout: .now() + 2)
    return false
  }
  let folder = try await OpenFolder(root: root, provider: provider)
  var refresh: Task<Void, Error>?
  var hits: [RankedHit] = []
  try await folder.searchUpdates(retry: false) {
    if refresh == nil {
      try Data("Sailboat".utf8).write(to: root.appending(path: "Last.md"))
      refresh = Task.detached {
        defer { listing.continuation.finish() }
        try folder.catalog.refresh()
      }
      for await _ in listing.stream { break }
    }
    defer { resume.signal() }
    hits = try folder.catalog.search(query: "Sailboat")
  }
  try await refresh?.value
  #expect(hits.map { $0.item.path } == ["Last.md"])
  try manager.removeItem(at: root)
  #expect(throws: VaultError.Unavailable) { try folder.catalog.refresh() }
  await #expect(throws: VaultError.Unavailable) {
    try await folder.searchUpdates(retry: false) { _ = try folder.catalog.search(query: "Sailboat") }
  }
}

@MainActor @Test func firstFolderAndRestoredNoteDoNotWaitForDescendants() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let sub = root.appending(path: "Later")
  try FileManager.default.createDirectory(at: sub, withIntermediateDirectories: true)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("Already here".utf8).write(to: root.appending(path: "First.md"))
  try Data("Deep".utf8).write(to: sub.appending(path: "Last.md"))
  let gate = DispatchSemaphore(value: 0)
  let provider = try FolderProvider(root: root) { file, _ in
    if file.lastPathComponent == "Last.md" { _ = gate.wait(timeout: .now() + 5) }
    return false
  }
  defer { gate.signal() }
  var folder = try await OpenFolder(root: root, provider: provider, priority: ["Later/Last.md"])
  for _ in 0..<20 where folder.files["First.md"] == nil { try await folder.nextListing() }
  try #require(!folder.listingFinished && folder.files["First.md"] != nil)
  #expect(folder.files["Later/Last.md"] == nil)
  let deep = try #require(fileTree(files: ["Later/Last.md"], folders: []).first { !$0.folder })
  let first = try #require(folder.files["First.md"])
  var tabs = NoteTabs()
  tabs.open(try OpenDocument(entry: first, folder: folder), for: .open(first))
  tabs.save(.offset(15))
  tabs.open(try OpenDocument(entry: deep, folder: folder), for: .newTab(deep))
  tabs.save(.offset(42))
  let session = NoteTabs.Session(folder: folder, tabs: tabs, barsHidden: false)
  let navigation = ReaderNavigation(tabs: session.restore(in: folder))
  let directory = FolderIndex(folder)
  await directory.restore(deep, navigation: navigation, missing: { Issue.record("Premature deletion") })
  #expect(navigation.tabs.tabs.map(\.place) == [.offset(15), .offset(42)])
  #expect(navigation.document?.fileText == "Deep")
  #expect(navigation.tabs.selected == 1)
  #expect(navigation.tabs.tabs[0].document?.downloading == true)
  directory.follow(deep.path, navigation: navigation, newTab: true)
  navigation.navigate(.open(first))
  gate.signal()
  while !folder.listingFinished { try await folder.nextListing() }
  directory.replace(folder)
  try await Task.sleep(for: .milliseconds(100))
  #expect(navigation.requested == .open(first))
  #expect(folder.files[deep.path] != nil)
  try await folder.prepareSearch()
  #expect(try folder.catalog.search(query: "Deep").count == 1)
}

@Test func localGenerationChangesOnReplacementWithRestoredDate() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let note = root.appending(path: "Tree.md")
  let date = Date(timeIntervalSince1970: 1_704_067_200)
  func write(_ value: String) throws {
    try Data(value.utf8).write(to: note)
    try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: note.path)
  }
  try write("pear")
  let provider = try FolderProvider(root: root)
  let first = try #require(provider.list().first)
  let folder = try await OpenFolder(root: root, provider: provider)
  try await folder.prepareSearch()
  try folder.catalog.refresh()
  #expect(folder.catalog.verificationRemaining().remaining == 0)
  try write("plum")
  let second = try #require(provider.list().first)
  #expect(first.modifiedNs == second.modifiedNs && first.sizeBytes == second.sizeBytes)
  if first.revision != nil { #expect(first.revision != second.revision) }
  try folder.catalog.refresh()
  #expect(try folder.vault.readText(path: "Tree.md") == "plum")
  #expect(try folder.catalog.search(query: "plum").count == 1)
}

@MainActor @Test func pendingReaderLinkKeepsItsHeadingAndCannotStealAnotherNavigation() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("# South".utf8).write(to: root.appending(path: "Tree.md"))
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Tree.md"])
  let navigation = ReaderNavigation()
  let directory = FolderIndex(folder)
  let url = try #require(Destination.loading(target: "Tree#South").url(target: nil))
  #expect(url.scheme == "datalith-waiting")
  let target = String(url.path(percentEncoded: false).dropFirst())
  directory.follow(target, navigation: navigation, newTab: false, relativeTo: "Index.md")
  for _ in 0..<20 where navigation.requested == nil { try await Task.sleep(for: .milliseconds(10)) }
  #expect(navigation.requested == .heading(entry, "South"))
  let other = ReaderNavigation()
  directory.follow(target, navigation: other, newTab: false, relativeTo: "Index.md")
  other.navigate(.newTab(entry))
  try await Task.sleep(for: .milliseconds(100))
  #expect(other.requested == .newTab(entry))
}
