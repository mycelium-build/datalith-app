import SwiftUI
import CryptoKit
import os
import XCTest

@testable import Datalith

final class ReviewTests: XCTestCase {
  private let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
  private var file: URL { root.appending(component: "Note.md") }
  private let identity = UUID().uuidString

  override func setUpWithError() throws {
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    try Data("Original".utf8).write(to: file)
  }

  override func tearDownWithError() throws {
    try? FileManager.default.removeItem(
      at: Autosave.journalURL(identity: identity, path: "Note.md", directory: .applicationSupportDirectory))
    try FileManager.default.removeItem(at: root)
  }

  @MainActor func testLocalListingChecksOnlyTheRootUntilForeground() throws {
    let subfolder = root.appending(component: "Nested")
    try FileManager.default.createDirectory(at: subfolder, withIntermediateDirectories: false)
    try Data().write(to: subfolder.appending(component: "Other.md"))
    let remote = OSAllocatedUnfairLock(initialState: false)
    let probes = OSAllocatedUnfairLock(initialState: [String]())
    let folder = Folder(
      root: root, rootUbiquity: { url in
        probes.withLock { $0.append(url.lastPathComponent) }
        return remote.withLock { $0 }
      }, cloud: { url in
        probes.withLock { $0.append(url.lastPathComponent) }
        return CloudItem(status: .notDownloaded)
      })
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: folder)
    XCTAssertEqual(try folder.list().filter { !$0.folder && $0.available }.count, 2)
    XCTAssertEqual(try folder.read(path: "Note.md"), Data("Original".utf8))
    remote.withLock { $0 = true }
    vault.busy = true
    vault.foreground()
    XCTAssertEqual(try folder.list().filter { !$0.folder && $0.available }.count, 2)
    XCTAssertEqual(probes.withLock { $0 }, [root.lastPathComponent])
    vault.busy = false
    XCTAssertEqual(try folder.list().filter { !$0.folder && !$0.available }.count, 2)
    XCTAssertEqual(probes.withLock { $0.sorted() },
      [root.lastPathComponent, root.lastPathComponent, "Note.md", "Other.md"].sorted())
    XCTAssertThrowsError(try folder.read(path: "Note.md"))
  }

  func testCloudAndUnknownRootsKeepFileChecks() throws {
    let probes: [@Sendable (URL) throws -> Bool?] = [
      { _ in true }, { _ in nil }, { _ in throw VaultError.Unavailable },
    ]
    for probe in probes {
      let folder = Folder(
        root: root, rootUbiquity: probe, cloud: { _ in CloudItem(status: .notDownloaded) })
      XCTAssertEqual(try folder.list().first?.available, false)
      XCTAssertThrowsError(try folder.read(path: "Note.md"))
    }
  }

  func testLinkToLocalFolderKeepsFileChecks() throws {
    let link = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createSymbolicLink(at: link, withDestinationURL: root)
    defer { try? FileManager.default.removeItem(at: link) }
    let folder = Folder(
      root: link, rootUbiquity: { _ in false }, cloud: { _ in CloudItem(status: .notDownloaded) })
    XCTAssertFalse(folder.isLocal)
    XCTAssertThrowsError(try folder.read(path: "Note.md"))
  }

  private final class CreatingDuringRefresh: MobileVault, @unchecked Sendable {
    private let first = OSAllocatedUnfairLock(initialState: true)
    let treeReady = DispatchSemaphore(value: 0)
    let created = DispatchSemaphore(value: 0)
    let readingUndo = DispatchSemaphore(value: 0)

    func waitFor(_ gate: DispatchSemaphore) -> Bool {
      gate.wait(timeout: .now() + 5) == .success
    }

    override func entries() throws -> [Entry] {
      let tree = try super.entries()
      if first.withLock({ value in defer { value = false }; return value }) {
        treeReady.signal()
        guard created.wait(timeout: .now() + 5) == .success else { throw VaultError.Unavailable }
      }
      return tree
    }

    override func createItem(parent: String, kind: TextKey, name: String) throws -> String {
      let path = try super.createItem(parent: parent, kind: kind, name: name)
      created.signal()
      guard readingUndo.wait(timeout: .now() + 5) == .success else { throw VaultError.Unavailable }
      return path
    }
  }

  @MainActor func testCreatingWhileRefreshReadsUndoHistory() async throws {
    // With undo history, the catalog lists the folder while holding operations.lock.
    do {
      let core = MobileVault(provider: Folder(root: root), readOnly: false)
      let catalog = try await index(core)
      try catalog.deleteItem(path: "Note.md")
    }
    let reading = DispatchSemaphore(value: 0)
    let resume = DispatchSemaphore(value: 0)
    let first = OSAllocatedUnfairLock(initialState: true)
    let folder = Folder(root: root, cloud: { url in
      if url.lastPathComponent == "New note.md",
        first.withLock({ value in defer { value = false }; return value })
      {
        reading.signal()
        guard resume.wait(timeout: .now() + 5) == .success else { throw VaultError.Unavailable }
      }
      return try CloudItem.metadata(url)
    })
    let core = CreatingDuringRefresh(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: folder)
    vault.name = "Review"
    vault.foreground()
    defer { core.created.signal(); core.readingUndo.signal(); resume.signal() }
    let ready = await Task.detached { core.waitFor(core.treeReady) }.value
    XCTAssertTrue(ready)
    vault.perform(.create(.newNote, "", "New note"))
    let locked = await Task.detached { core.waitFor(reading) }.value
    XCTAssertTrue(locked)
    let catalog = try XCTUnwrap(vault.catalog)
    XCTAssertThrowsError(try catalog.recoveryCopies()) {
      XCTAssertEqual($0 as? VaultError, .Unavailable)
    }
    core.readingUndo.signal()
    try await Task.sleep(for: .milliseconds(200))
    resume.signal()
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.newTitle == nil && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.newTitle, "New note")
    XCTAssertEqual(vault.undoOptions.count, 1)
    XCTAssertNil(vault.error)
  }

  @MainActor private func openNote(_ provider: Folder) async throws -> Vault {
    let core = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: provider)
    vault.current = try XCTUnwrap(try core.entries().first { $0.path == "Note.md" })
    vault.source = "Original"
    vault.beginEditing()
    while vault.busy { await Task.yield() }
    XCTAssertNotNil(vault.autosave)
    return vault
  }

  func testDefaultRootProbeDoesNotReportMissingFolderAsLocal() throws {
    let folder = Folder(root: root)
    XCTAssertTrue(folder.isLocal)
    let missing = root.appending(component: "Missing")
    XCTAssertNotEqual(try? folder.rootUbiquity(missing), false)
  }

  @MainActor private func showDocument(_ vault: Vault) throws -> UIWindow {
    let host = UIHostingController(rootView: Document().environment(vault).environment(Typography()))
    let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
    let window = UIWindow(windowScene: scene)
    window.rootViewController = host
    window.isHidden = false
    window.layoutIfNeeded()
    return window
  }

  @MainActor private func waitForAlert(_ window: UIWindow) async throws -> UIAlertController {
    let deadline = ContinuousClock.now + .seconds(3)
    while window.rootViewController?.presentedViewController == nil && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    return try XCTUnwrap(window.rootViewController?.presentedViewController as? UIAlertController)
  }

  @MainActor func testConflictWaitsForOtherAlertsAfterReopeningDraft() async throws {
    let folder = Folder(root: root)
    let first = try await openNote(folder)
    try Data("Outside".utf8).write(to: file)
    first.autosave?.edit("Mine")
    _ = await first.autosave?.flush()
    XCTAssertTrue(first.conflict)
    let reopened = try await openNote(folder)
    XCTAssertTrue(reopened.conflict)
    XCTAssertEqual(reopened.autosave?.value, "Mine")
    reopened.error = text(key: .unavailable)
    reopened.conflictCopies = ["Copy.md"]
    let window = try showDocument(reopened)
    defer { window.isHidden = true }
    try await Task.sleep(for: .milliseconds(400))
    XCTAssertNil(window.rootViewController?.presentedViewController)
    reopened.conflictCopies = []
    try await Task.sleep(for: .milliseconds(400))
    XCTAssertNil(window.rootViewController?.presentedViewController)
    reopened.error = nil
    let alert = try await waitForAlert(window)
    XCTAssertEqual(alert.title, text(key: .conflict))
    XCTAssertTrue(alert.actions.contains { $0.title == text(key: .keepCopy) })
  }

  @MainActor func testRefusedWriteOffersRecoveryWithoutClaimingConflict() async throws {
    let folder = Folder(root: root, rootUbiquity: { _ in false }, cloud: { _ in
      throw VaultError.Unavailable
    })
    let vault = try await openNote(folder)
    vault.autosave?.edit("Mine")
    vault.finishEditing()
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.autosave?.failure, .Unavailable)
    XCTAssertTrue(Autosave.hasDraft(identity: identity, path: "Note.md"))
    let window = try showDocument(vault)
    defer { window.isHidden = true }
    let alert = try await waitForAlert(window)
    XCTAssertEqual(alert.title, text(key: .saveFailed))
    XCTAssertTrue(alert.actions.contains { $0.title == text(key: .keepCopy) })
  }

  @MainActor func testRefusedTaskWriteReportsSaveFailure() async throws {
    let path = "List.todotxt"
    try Data().write(to: root.appending(component: path))
    let folder = Folder(root: root, rootUbiquity: { _ in false }, cloud: { _ in
      throw VaultError.Unavailable
    })
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: folder)
    vault.current = try XCTUnwrap(try core.entries().first { $0.path == path })
    vault.taskDraft = TaskDraft()
    defer { vault.taskDraft = nil }
    vault.taskText = "Pain"
    vault.taskDraft?.submit()
    vault.saveSubmitted()
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.error, text(key: .taskEditFailed))
    XCTAssertEqual(vault.taskDraft?.queued, ["Pain"])
  }

  @MainActor private func saveCopy(_ vault: Vault, originalExists: Bool) async throws {
    let editor = try XCTUnwrap(vault.autosave)
    editor.edit("My changes")
    vault.finishEditing()
    while vault.busy { await Task.yield() }
    XCTAssertTrue(vault.conflict)
    XCTAssertTrue(Autosave.hasDraft(identity: identity, path: "Note.md"))
    XCTAssertEqual(FileManager.default.fileExists(atPath: file.path), originalExists)
    guard vault.conflict else { return }
    vault.resolveConflict(keep: true)
    while vault.busy { await Task.yield() }
    XCTAssertFalse(vault.editing)
    XCTAssertFalse(Autosave.hasDraft(identity: identity, path: "Note.md"))
    let path = try XCTUnwrap(vault.current?.path)
    if originalExists { XCTAssertNotEqual(path, "Note.md") } else { XCTAssertEqual(path, "Note.md") }
    XCTAssertEqual(try String(contentsOf: root.appending(path: path), encoding: .utf8), "My changes")
  }

  @MainActor func testMovedNoteWithConnectedProviderOffersCopy() async throws {
    let vault = try await openNote(Folder(root: root))
    let moved = root.appending(component: "Moved.md")
    try FileManager.default.moveItem(at: file, to: moved)
    try await saveCopy(vault, originalExists: false)
    XCTAssertEqual(try Data(contentsOf: file), Data("My changes".utf8))
    XCTAssertEqual(try String(contentsOf: moved, encoding: .utf8), "Original")
  }

  @MainActor func testDeletedNoteWithConnectedProviderOffersCopy() async throws {
    let vault = try await openNote(Folder(root: root))
    try FileManager.default.removeItem(at: file)
    try await saveCopy(vault, originalExists: false)
    XCTAssertEqual(try Data(contentsOf: file), Data("My changes".utf8))
  }

  @MainActor func testOfflineOldCopyCannotBeOverwrittenButCanExitEditing() async throws {
    let offline = root.appending(component: ".offline")
    let folder = Folder(
      root: root, cloud: { url in
        let old = url.lastPathComponent == "Note.md" && FileManager.default.fileExists(atPath: offline.path)
        return CloudItem(status: old ? .downloaded : .current)
      }, requestDownload: { _ in throw URLError(.notConnectedToInternet) })
    let vault = try await openNote(folder)
    try Data().write(to: offline)
    try await saveCopy(vault, originalExists: true)
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "Original")
  }
}

extension ReviewTests {
  private func index(_ core: MobileVault) async throws -> MobileCatalog {
    let catalog = try core.openCatalog(identity: identity)
    let deadline = ContinuousClock.now + .seconds(5)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(catalog.state(), .ready)
    return catalog
  }

  func testRecoverySnapshotAfterTemporaryJournalContention() async throws {
    let core = MobileVault(provider: Folder(root: root), readOnly: false)
    let catalog = try await index(core)
    let hash = SHA256.hash(data: Data(identity.utf8)).map { String(format: "%02x", $0) }.joined()
    let cache = URL.applicationSupportDirectory.appending(path: "mobile-vaults/" + hash)
    // The catalog creates its lock lazily on the first journal read.
    XCTAssertTrue(try catalog.pendingRelocation().isEmpty)
    let file = try FileHandle(forWritingTo: cache.appending(component: "operations.lock"))
    defer { try? file.close() }
    XCTAssertEqual(flock(file.fileDescriptor, LOCK_EX | LOCK_NB), 0)
    XCTAssertThrowsError(try catalog.pendingRelocation())
    let reader = Vault.RecoveryReader()
    let snapshot = Task { try await reader.read(catalog, writable: true) }
    try await Task.sleep(for: .milliseconds(80))
    XCTAssertEqual(flock(file.fileDescriptor, LOCK_UN), 0)
    let result = try await snapshot.value
    XCTAssertTrue(result.2.isEmpty)
  }

  func testHiddenFilesOnlyPreventDeletion() async throws {
    let provider = Folder(root: root)
    let core = MobileVault(provider: provider, readOnly: false)
    let sub = root.appending(component: "Folder")
    try FileManager.default.createDirectory(at: sub, withIntermediateDirectories: false)
    try Data().write(to: sub.appending(component: ".DS_Store"))
    try Data().write(to: sub.appending(component: ".secret.md"))
    try Data("Public".utf8).write(to: sub.appending(component: "Visible.md"))
    let catalog = try await index(core)
    let tree = try core.entries()
    let folder = try XCTUnwrap(tree.first { $0.path == "Folder" })
    let note = try XCTUnwrap(tree.first { $0.path == "Note.md" })
    for action: FileOperation in [
      .rename(folder, "Renamed"), .move(folder, "Other"), .duplicate(folder), .delete(folder),
      .rename(note, "Title.md"), .move(note, "Folder"),
    ] {
      for path in try provider.dependencies(of: action) {
        XCTAssertFalse(path.split(separator: "/").contains { $0.hasPrefix(".") })
        _ = try await provider.requiresDownload(path)
      }
    }
    XCTAssertThrowsError(try catalog.deleteItem(path: folder.path)) {
      XCTAssertEqual($0 as? VaultError, .UnlistedChildren)
    }
    let copy = try catalog.duplicate(path: folder.path)
    XCTAssertEqual(try core.readText(path: copy + "/Visible.md"), "Public")
    let renamed = try catalog.renameItem(path: note.path, name: "Title.md")
    let moved = try catalog.moveItem(path: renamed.path, parent: folder.path)
    XCTAssertEqual(try core.readText(path: moved.path), "Original")
    let result = try catalog.renameItem(path: folder.path, name: "Renamed")
    XCTAssertTrue(FileManager.default.fileExists(atPath: root.appending(path: result.path + "/.DS_Store").path))
  }
}

extension ReviewTests {
  func testRenameSkipsUnrelatedDownloadsAndReportsUnchangedLinks() async throws {
    let unavailable = root.appending(component: "Offline.md")
    try Data("[[Note]]".utf8).write(to: unavailable)
    let sub = root.appending(component: "Folder")
    try FileManager.default.createDirectory(at: sub, withIntermediateDirectories: false)
    try Data().write(to: sub.appending(component: "Nested.md"))
    let provider = Folder(
      root: root, cloud: { url in
        CloudItem(status: url.lastPathComponent == "Offline.md" ? .notDownloaded : .current)
      }, requestDownload: { url in XCTFail("Unrelated download: \(url.lastPathComponent)") })
    let core = MobileVault(provider: provider, readOnly: false)
    let catalog = try await index(core)
    let tree = try core.entries()
    let note = try XCTUnwrap(tree.first { $0.path == "Note.md" })
    let folder = try XCTUnwrap(tree.first { $0.path == "Folder" })
    let rename = FileOperation.rename(note, "Title.md")
    XCTAssertEqual(try provider.dependencies(of: rename), [note.path])
    XCTAssertEqual(try provider.dependencies(of: .move(note, "Folder")), [note.path])
    XCTAssertEqual(try provider.dependencies(of: .rename(folder, "Next")), ["Folder/Nested.md"])
    let (path, failures) = try rename.apply(to: core, catalog: catalog)
    XCTAssertEqual(path, "Title.md")
    XCTAssertTrue(failures.contains("Offline.md"))
    XCTAssertEqual(try Data(contentsOf: unavailable), Data("[[Note]]".utf8))
  }
}

extension ReviewTests {
  func testTableAliasesStayWithinTheEditor() async throws {
    let source = "| Link |\n|---|\n| [[Note\\|Name]] |\n| ![[photo.png\\|200]] |\n"
    let catalog = try await index(MobileVault(provider: Folder(root: root), readOnly: false))
    let blocks = catalog.reader(current: "Note.md", source: source).blocks
    let spans = blocks.flatMap { block -> [NoteSpan] in
      guard case .table(let headers, let rows) = block.content else { return [] }
      return (headers + rows.flatMap { $0 }).flatMap { $0 }
    }
    XCTAssertFalse(spans.isEmpty)
    for span in spans {
      XCTAssertLessThanOrEqual(span.sourceStart, span.sourceEnd)
      XCTAssertLessThanOrEqual(Int(span.sourceEnd), source.utf16.count)
    }
  }
}

extension ReviewTests {
  func testStylingRejectsReversedAndOutOfBoundsRanges() {
    XCTAssertNil(NSRange(sourceStart: 12, sourceEnd: 8, limit: 15))
    XCTAssertNil(NSRange(sourceStart: 1, sourceEnd: .max, limit: 15))
    XCTAssertEqual(NSRange(sourceStart: 4, sourceEnd: 8, limit: 8), NSRange(location: 4, length: 4))
  }
}

extension ReviewTests {
  @MainActor func testFailedOrCancelledPreparationAfterTitleLeavesReadingAvailable() async throws {
    for cancel in [false, true] {
      let provider = Folder(
        root: root, cloud: { _ in CloudItem(status: .downloaded) },
        requestDownload: { _ in if !cancel { throw URLError(.notConnectedToInternet) } })
      let core = MobileVault(provider: provider, readOnly: false)
      let vault = Vault(core: core, identity: identity, folder: provider)
      let note = try XCTUnwrap(try core.entries().first)
      vault.current = note
      vault.source = "Original"
      vault.editing = true
      vault.newTitle = note.title
      vault.newTitle = nil
      vault.beginEditing()
      if cancel {
        let deadline = ContinuousClock.now + .seconds(3)
        while vault.downloading == nil && ContinuousClock.now < deadline {
          try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(vault.downloading, note.path)
        vault.cancelDownload()
      }
      while vault.busy { await Task.yield() }
      XCTAssertNil(vault.autosave)
      XCTAssertFalse(vault.editing)
      XCTAssertEqual(vault.error, cancel ? nil : text(key: .currentUnavailable))
      XCTAssertEqual(vault.source, "Original")
    }
  }

  @MainActor func testChangedTaskListCannotStartStaleEdit() async throws {
    let list = root.appending(component: "Tasks.todotxt")
    try Data("External".utf8).write(to: list)
    let provider = Folder(root: root)
    let core = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: provider)
    vault.current = try XCTUnwrap(try core.entries().first { $0.path == "Tasks.todotxt" })
    vault.source = "Earlier"
    vault.prepareEditor { XCTFail("Stale list entered editing") }
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "External")
    XCTAssertEqual(vault.error, text(key: .conflict))
    XCTAssertFalse(vault.editing)
  }
}

extension ReviewTests {
  @MainActor func testOldCopyNoticeAndCurrentVersionArrival() async throws {
    let ready = root.appending(component: ".ready")
    let provider = Folder(
      root: root, cloud: { _ in
        CloudItem(status: FileManager.default.fileExists(atPath: ready.path) ? .current : .downloaded)
      }, requestDownload: { _ in })
    let core = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: provider)
    vault.entries = try core.entries()
    let entry = try XCTUnwrap(vault.entries.first)
    vault.select(entry)
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.current == nil, ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertTrue(vault.olderCopy)
    XCTAssertEqual(vault.source, "Original")
    try Data("From the Mac".utf8).write(to: file)
    try Data().write(to: ready)
    while (vault.olderCopy || vault.source != "From the Mac"), ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertFalse(vault.olderCopy)
    XCTAssertEqual(vault.source, "From the Mac")
    XCTAssertEqual(vault.current, entry)
    XCTAssertFalse(vault.editing)
  }
}

extension ReviewTests {
  @MainActor func testSuccessfulTitleChangeKeepsEditorAndWritesToRenamedNote() async throws {
    let provider = Folder(root: root)
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: identity, folder: provider)
    vault.name = "Review"
    defer {
      UserDefaults.standard.removeObject(forKey: "lastFile:" + identity)
      UserDefaults.standard.removeObject(forKey: "folders:" + identity)
      try? FileManager.default.removeItem(
        at: Autosave.journalURL(identity: identity, path: "Title.md", directory: .applicationSupportDirectory))
    }
    vault.foreground()
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    let entry = try XCTUnwrap(vault.entries.first)
    vault.current = entry
    vault.source = "Original"
    vault.editing = true
    vault.newTitle = "Title"
    vault.perform(.rename(entry, "Title.md"))
    while vault.busy && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertNil(vault.newTitle)
    XCTAssertEqual(vault.current?.path, "Title.md")
    XCTAssertTrue(vault.editing)
    let editor = try XCTUnwrap(vault.autosave)
    editor.edit("Body")
    vault.finishEditing()
    while vault.busy { await Task.yield() }
    XCTAssertFalse(vault.editing)
    XCTAssertEqual(try session.readText(path: "Title.md"), "Body")
    XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
  }
}

extension ReviewTests {
  private final class Version: ConflictVersion {
    let url: URL
    var isResolved = false
    init(_ url: URL) { self.url = url }
  }

  @MainActor func testBinaryVersionsKeepExactBytesAndResolveOnlyAfterPublication() throws {
    let provider = Folder(root: root)
    let session = MobileVault(provider: provider, readOnly: false)
    let bytes = Data([0, 0xFF, 0x80, 0xCC, 0x0D, 0x0A])
    let remote = root.appending(component: ".version")
    try bytes.write(to: remote)
    let failure = Version(root.appending(component: ".missing"))
    for name in ["Photo.png", "Report.pdf", "Unreadable.md"] {
      try Data([0xFE]).write(to: root.appending(component: name))
      let vault = Vault(core: session, identity: identity, folder: provider)
      vault.entries = try session.entries()
      XCTAssertTrue(vault.versionPaths.contains(name))
      let version = Version(remote)
      let result = provider.preserveVersions(in: session, paths: [name]) { _ in [failure, version] }
      XCTAssertTrue(version.isResolved)
      XCTAssertFalse(failure.isResolved)
      XCTAssertEqual(result.failed, [name])
      let copy = try XCTUnwrap(result.copies.first)
      XCTAssertNotEqual(copy, name)
      XCTAssertEqual((copy as NSString).pathExtension, (name as NSString).pathExtension)
      XCTAssertEqual(try provider.read(path: copy), bytes)
      XCTAssertEqual(try provider.read(path: name), Data([0xFE]))
    }
  }
}

extension ReviewTests {
  @MainActor func testRemovingAVaultOffersDraftAndDeletedFilesBeforeHiding() async throws {
    let defaults = UserDefaults.standard
    let before = defaults.data(forKey: "recents")
    defer { defaults.set(before, forKey: "recents") }
    let vault = Vault()
    let recent = try Recent.identify(root, among: [])
    vault.recents = [recent]
    let draft = Autosave.Draft(expected: "Original", value: "Brouillon", identity: recent.id, path: "Note.md")
    let journal = Autosave.journalURL(identity: recent.id, path: "Note.md", directory: root)
    try JSONEncoder().encode(draft).write(to: journal)
    var removal = await vault.requestRemoval(recent, directory: root)
    XCTAssertEqual(vault.recents.first?.id, recent.id)
    XCTAssertEqual(removal?.id, recent.id)
    XCTAssertEqual(try removal?.drafts(directory: root).first?.value, draft.value)
    removal = nil
    try FileManager.default.removeItem(at: journal)
    let session = MobileVault(provider: Folder(root: root), readOnly: false)
    let catalog = try session.openCatalog(identity: recent.id)
    let deadline = ContinuousClock.now + .seconds(5)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try catalog.deleteItem(path: "Note.md")
    removal = await vault.requestRemoval(recent, directory: root)
    XCTAssertEqual(vault.recents.first?.id, recent.id)
    XCTAssertEqual(removal?.id, recent.id)
    removal = nil
    XCTAssertEqual(try catalog.undoDelete(), "Note.md")
    removal = await vault.requestRemoval(recent, directory: root)
    XCTAssertTrue(vault.recents.isEmpty)
    XCTAssertNil(removal)
  }

  func testReconnectRefusesARealAutosaveDraft() async throws {
    let older = root.appending(component: "Original")
    try FileManager.default.createDirectory(at: older, withIntermediateDirectories: false)
    let old = try Recent.identify(older, among: [])
    let recent = try Recent.identify(root, among: [])
    let journal = Autosave.journalURL(identity: recent.id, path: "Note.md", directory: root)
    let draft = Autosave.Draft(expected: "Original", value: "Pending", identity: recent.id, path: "Note.md")
    try JSONEncoder().encode(draft).write(to: journal)
    do {
      _ = try await Recent.reconnect(root, among: [old, recent], reopening: old.id, directory: root)
      XCTFail("Hid another vault with an unsaved draft")
    } catch VaultError.Conflict {}
    XCTAssertEqual(try recent.drafts(directory: root).first?.value, "Pending")
  }
}

extension ReviewTests {
  @MainActor func testCancelledPickerAndOrdinaryOpenDropThePreviousIdentity() throws {
    let old = try Recent.identify(root, among: [])
    let vault = Vault()
    vault.beginPicking(continuing: old)
    vault.cancelPicking()
    XCTAssertNil(vault.reconnecting)
    XCTAssertNil(vault.picked)
    vault.beginPicking(continuing: old)
    vault.picked = root
    vault.beginPicking()
    XCTAssertNil(vault.reconnecting)
    XCTAssertNil(vault.picked)
  }
}

extension ReviewTests {
  private final class ScanGate: @unchecked Sendable {
    private let lock = NSLock()
    private var waiting = true
    let entered = DispatchSemaphore(value: 0)
    let resume = DispatchSemaphore(value: 0)

    func folder(_ root: URL, waitFor name: String = "Note.md") -> Folder {
      Folder(root: root, cloud: { [self] url in
        if url.lastPathComponent == name && lock.withLock({
          defer { waiting = false }
          return waiting
        }) {
          entered.signal()
          guard resume.wait(timeout: .now() + 15) == .success else { throw VaultError.Unavailable }
        }
        return CloudItem()
      })
    }

    private func waitForScan() -> Bool { entered.wait(timeout: .now() + 5) == .success }

    func started() async -> Bool {
      await Task.detached { self.waitForScan() }.value
    }
  }

  @MainActor func testTwoRefreshRequestsDuringScanLeaveSearchAvailable() async throws {
    let gate = ScanGate()
    let folder = gate.folder(root)
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: folder)
    vault.name = "Review"
    vault.foreground()
    defer { gate.resume.signal() }
    let started = await gate.started()
    XCTAssertTrue(started)
    XCTAssertEqual(vault.indexState, .loading)
    vault.foreground()
    vault.foreground()
    gate.resume.signal()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.generation < 4 && vault.indexState != .error && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    XCTAssertEqual(vault.indexState, .ready)
    XCTAssertNil(vault.error)
    let catalog = try XCTUnwrap(vault.catalog)
    XCTAssertEqual(try catalog.search(query: "Original").first?.item.path, "Note.md")
  }

  @MainActor func testImmediateReopenDuringFirstScanWaitsForSearch() async throws {
    let gate = ScanGate()
    let folder = gate.folder(root)
    let original = MobileVault(provider: folder, readOnly: false)
    let previous = try original.openCatalog(identity: identity)
    let started = await gate.started()
    XCTAssertTrue(started)
    defer { gate.resume.signal() }
    let provider = Folder(root: root)
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: identity, folder: provider)
    vault.name = "Review"
    vault.foreground()
    try await Task.sleep(for: .milliseconds(3500))
    XCTAssertEqual(previous.state(), .loading)
    XCTAssertEqual(vault.indexState, .loading)
    XCTAssertNil(vault.error)
    gate.resume.signal()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    XCTAssertEqual(vault.indexState, .ready)
    XCTAssertNil(vault.error)
    let catalog = try XCTUnwrap(vault.catalog)
    XCTAssertEqual(try catalog.search(query: "Original").first?.item.path, "Note.md")
  }

  @MainActor func testRecoveredDraftWaitsForInitialTree() async throws {
    try Data().write(to: root.appending(component: "Other.md"))
    let gate = ScanGate()
    let folder = gate.folder(root, waitFor: "Other.md")
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: identity, folder: folder)
    vault.name = "Review"
    defer {
      UserDefaults.standard.removeObject(forKey: "lastFile:" + identity)
      UserDefaults.standard.removeObject(forKey: "folders:" + identity)
      gate.resume.signal()
    }
    let entry = try XCTUnwrap(fileTree(files: ["Note.md"], folders: []).first)
    let journal = Autosave.journalURL(identity: identity, path: entry.path, directory: .applicationSupportDirectory)
    try JSONEncoder().encode(Autosave.Draft(expected: "Original", value: "Pending")).write(to: journal)
    vault.foreground()
    let started = await gate.started()
    XCTAssertTrue(started)
    vault.select(entry)
    try await Task.sleep(for: .milliseconds(200))
    XCTAssertNil(vault.current)
    XCTAssertNil(vault.autosave)
    XCTAssertEqual(try Data(contentsOf: file), Data("Original".utf8))
    gate.resume.signal()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.autosave == nil && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    let editor = try XCTUnwrap(vault.autosave)
    let saved = await editor.flush()
    XCTAssertTrue(saved)
    XCTAssertEqual(try Data(contentsOf: file), Data("Pending".utf8))
  }
}

extension ReviewTests {
  func testTapMapsRepeatedWordsAndFormattingToTheirSource() throws {
    let source = "🌙 Word **Word** and [Word](https://example.org)\r\n\r\nWord"
    let note = try documentationCatalog().reader(current: "Test.md", source: source)
    guard case .paragraph(let first) = note.blocks.first?.content,
      case .paragraph(let last) = note.blocks.last?.content
    else { return XCTFail("Missing paragraphs") }
    let raw = source as NSString
    let strong = raw.range(of: "**Word**").location + 2
    XCTAssertEqual(NoteAnchor.sourceOffset(in: source, spans: first, hit: 1), 0)
    XCTAssertEqual(NoteAnchor.sourceOffset(in: source, spans: first, hit: 4), 4)
    XCTAssertEqual(NoteAnchor.sourceOffset(in: source, spans: first, hit: 9), strong + 1)
    XCTAssertNil(NoteAnchor.sourceOffset(in: source, spans: first, hit: 18))
    XCTAssertNil(NoteAnchor.sourceOffset(in: source, spans: first, hit: -1))
    XCTAssertEqual(NoteAnchor.sourceOffset(in: source, spans: last, hit: 0), raw.length - 4)
    XCTAssertNil(NoteAnchor.sourceOffset(in: "", spans: first, hit: 0))
  }

  func testTapSkipsMarkdownAndFollowsWrappedLines() {
    let source = "~~~\r\nlet a = 1\r\nlet b = 2\r\n~~~"
    let code = "let a = 1\nlet b = 2\n"
    XCTAssertEqual(
      NoteAnchor.sourceOffset(
        in: source, start: 0, end: UInt32(source.utf16.count), display: code, hit: 14),
      (source as NSString).range(of: "b").location)
    XCTAssertEqual(
      NoteAnchor.sourceOffset(in: "Duo-Pro", start: 0, end: 7, display: "Duo-\nPro", hit: 5), 4)
    XCTAssertNil(NoteAnchor.sourceOffset(in: "bad", start: 3, end: 2, display: "b", hit: 0))
  }

  @MainActor func testTappedAnchorSurvivesEditorPreparation() async throws {
    let folder = Folder(root: root)
    let session = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: session, identity: identity, folder: folder)
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "Note.md" })
    vault.source = "Original"
    let anchor = NoteAnchor(offset: 4, y: 188)
    vault.beginEditing(near: anchor)
    while vault.busy { await Task.yield() }
    let writer = try XCTUnwrap(vault.autosave)
    XCTAssertEqual(writer.entryAnchor, anchor)
    XCTAssertEqual(writer.selection, NSRange(location: 4, length: 0))
  }
}

extension ReviewTests {
  func testFilesDrawerYieldsToScrollableContent() {
    XCTAssertFalse(SlidingDrawer.canStart(open: true, offset: 75, left: -2, right: 90))
    XCTAssertTrue(SlidingDrawer.canStart(open: true, offset: 90, left: -2, right: 90))
    XCTAssertFalse(SlidingDrawer.canStart(open: false, offset: 5, left: -2, right: 90))
    XCTAssertTrue(SlidingDrawer.canStart(open: false, offset: -2, left: -2, right: 90))
  }
}

extension ReviewTests {
  func testAutomaticRemoteImagesAreLimitedToTheVisibleNote() throws {
    let https = try XCTUnwrap(URL(string: "https://example.invalid/title.png"))
    let http = try XCTUnwrap(URL(string: "http://example.invalid/title.png"))
    XCTAssertTrue(RemoteImage.permitted(https, noteVisible: true, cover: false))
    XCTAssertFalse(RemoteImage.permitted(http, noteVisible: true, cover: false))
    XCTAssertFalse(RemoteImage.permitted(https, noteVisible: false, cover: false))
    XCTAssertFalse(RemoteImage.permitted(https, noteVisible: true, cover: true))
    XCTAssertFalse(RemoteImage.permitted(nil, noteVisible: true, cover: false))
    XCTAssertFalse(RemoteImage.permitted(
      URL(string: "https://user@example.invalid/title.png"), noteVisible: true, cover: false))
  }
}

extension ReviewTests {
  func testBackupExclusionFollowsPrivateIndexesAndReplacedJournals() throws {
    let key = SHA256.hash(data: Data(identity.utf8)).map { String(format: "%02x", $0) }.joined()
    let base = root.appending(path: "mobile-vaults/" + key)
    let database = base.appending(component: ".datalith")
    let search = database.appending(component: "search_index")
    try FileManager.default.createDirectory(at: search, withIntermediateDirectories: true)
    let cache = ["catalog.db", "catalog.db-wal", "catalog.db-shm", "relocation.json"]
      .map { database.appending(component: $0) } + [base.appending(component: "versions.json")]
    for index in 0...1 {
      for url in cache { try Data([UInt8(index)]).write(to: url, options: .atomic) }
      try PrivateFiles.protect(in: root, identity: index == 0 ? nil : identity)
      for url in cache + [search] {
        let fresh = URL(fileURLWithPath: url.path)
        XCTAssertEqual(try fresh.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
      }
    }
    XCTAssertNotEqual(try file.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
    XCTAssertEqual(try Data(contentsOf: file), Data("Original".utf8))
  }
}

extension ReviewTests {
  private struct GlyphProbe: TextRenderer {
    final class Capture {
      var offsets = Set<Int>()
    }
    let capture: Capture
    let display: String

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
      for line in layout {
        for run in line {
          for glyph in run {
            let frame = glyph.typographicBounds.rect
            let point = CGPoint(x: frame.midX, y: frame.midY)
            if let hit = layout.noteHit(at: point, in: display) {
              capture.offsets.insert(hit.offset)
            }
          }
        }
        context.draw(line)
      }
    }
  }

  @MainActor func testSwiftUIGlyphHitsAcrossSoftWrapAndBlankLine() {
    var text = AttributedString("🌙 Word ")
    var bold = AttributedString("Word")
    bold.inlinePresentationIntent = .stronglyEmphasized
    text.append(bold)
    text.append(AttributedString("\n\nLine 2"))
    let capture = GlyphProbe.Capture()
    let content = Text(text).font(.system(size: 18))
      .textRenderer(GlyphProbe(capture: capture, display: String(text.characters))).frame(width: 83)
    XCTAssertNotNil(ImageRenderer(content: content).cgImage)
    XCTAssertTrue(capture.offsets.isSuperset(of: [0, 3, 8, 14, 19]))
    XCTAssertTrue(capture.offsets.isDisjoint(with: [1, 12, 13]))
  }
}

extension ReviewTests {
  func testTitleDraftOnlyIgnoresMissingDirectory() throws {
    let recent = try Recent.identify(root, among: [])
    XCTAssertNil(try recent.titleDraft(directory: root.appending(component: "Missing")))
    XCTAssertThrowsError(try recent.titleDraft(directory: file))
  }

  private func journal(_ path: String) -> URL {
    Autosave.journalURL(identity: identity, path: path, directory: .applicationSupportDirectory)
  }

  @MainActor private func typeDuringRename(occupied: Bool, storageError: Bool = false) async throws {
    let fail = OSAllocatedUnfairLock(initialState: false)
    let provider = Folder(root: root, cloud: { _ in
      if fail.withLock({ armed in
        defer { armed = false }
        return armed
      }) { throw VaultError.Unavailable }
      return CloudItem()
    })
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: identity, folder: provider)
    let target = root.appending(component: "Title.md")
    if occupied { try Data("Existing".utf8).write(to: target) }
    vault.name = "Review"
    defer {
      for key in ["lastFile:" + identity, "folders:" + identity, "newTitle:" + identity + "/Note.md"] {
        UserDefaults.standard.removeObject(forKey: key)
      }
      try? FileManager.default.removeItem(at: journal("Title.md"))
    }
    vault.foreground()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    let entry = try XCTUnwrap(vault.entries.first { $0.path == "Note.md" })
    vault.current = entry
    vault.source = "Original"
    vault.editing = true
    vault.newTitle = "Title"
    fail.withLock { $0 = storageError }
    vault.perform(.rename(entry, "Title.md"))
    XCTAssertNil(vault.newTitle)
    let editor = try XCTUnwrap(vault.autosave)
    editor.edit("First")
    vault.finishEditing()
    vault.flushBackground()
    editor.edit("First and last")
    let draft = try JSONSerialization.jsonObject(with: Data(contentsOf: journal("Note.md"))) as? [String: String]
    XCTAssertEqual(draft?["value"], "First and last")
    XCTAssertEqual(draft?["renamingTo"], "Title.md")
    XCTAssertFalse(vault.canOpenDrawer)
    let premature = await editor.flush()
    XCTAssertFalse(premature)
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "Original")
    while vault.busy && ContinuousClock.now < deadline { try await Task.sleep(for: .milliseconds(10)) }
    XCTAssertFalse(vault.busy)
    XCTAssertTrue(vault.autosave === editor)
    XCTAssertTrue(vault.editing)
    let failed = occupied || storageError
    XCTAssertEqual(vault.error != nil, failed)
    if failed { XCTAssertTrue(vault.error?.contains("Title") == true) }
    XCTAssertEqual(vault.current?.path, failed ? "Note.md" : "Title.md")
    let saved = await editor.flush()
    XCTAssertTrue(saved)
    XCTAssertFalse(vault.conflict)
    XCTAssertEqual(try session.readText(path: failed ? "Note.md" : "Title.md"), "First and last")
    if occupied { XCTAssertEqual(try session.readText(path: "Title.md"), "Existing") }
    XCTAssertEqual(try session.entries().count, occupied ? 2 : 1)
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal("Note.md").path))
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal("Title.md").path))
  }

  @MainActor func testTypingDuringTitleRename() async throws {
    try await typeDuringRename(occupied: false)
  }

  @MainActor func testTypingDuringOccupiedTitleRename() async throws {
    try await typeDuringRename(occupied: true)
  }

  @MainActor func testTypingDuringTitleStorageError() async throws {
    try await typeDuringRename(occupied: false, storageError: true)
  }

  @MainActor private func reopenTitle(
    moved: Bool = false, applied: Bool = false, staged: Bool = false,
    pending: String? = nil, occupied: Bool = false, refused: Bool = false
  ) async throws {
    let defaults = UserDefaults.standard
    let keys = ["lastVault", "recents", "lastFile:" + identity, "folders:" + identity,
                "newTitle:" + identity + "/Note.md"]
    let previous = keys.map { defaults.object(forKey: $0) }
    defer {
      for (key, value) in zip(keys, previous) { defaults.set(value, forKey: key) }
      try? FileManager.default.removeItem(at: journal("Title.md"))
    }
    let recent = try Recent.identify(root, among: [], reopening: identity)
    let target = root.appending(component: "Title.md")
    let link = root.appending(component: "Link.md")
    if pending != nil { try Data("[[Note]]".utf8).write(to: link) }
    if occupied { try Data("Taken".utf8).write(to: target) }
    if moved { try FileManager.default.moveItem(at: file, to: target) }
    if staged {
      try FileManager.default.moveItem(at: file, to: root.appending(component: "Datalith-rename-1.md"))
    }
    let path = applied ? "Title.md" : "Note.md"
    var draft = ["identity": identity, "path": path, "expected": "Original", "value": "All keys"]
    let hash = SHA256.hash(data: Data(identity.utf8)).map { String(format: "%02x", $0) }.joined()
    let cache = URL.applicationSupportDirectory.appending(path: "mobile-vaults/" + hash)
    let relocation = cache.appending(component: "relocation.json")
    if let pending {
      draft["renamingTo"] = pending
    } else if applied {
      draft["renamedFrom"] = "Note.md"
    } else {
      draft["renamingTo"] = staged ? "note.md" : "Title.md"
      try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
      let plan = staged
        ? #"["Note.md","note.md",false,[],"Datalith-rename-1.md"]"#
        : #"["Note.md","Title.md",false,[],null]"#
      try Data(plan.utf8).write(to: relocation)
    }
    try PrivateFiles.write(draft, to: journal(path))
    // Defaults can still contain the last title edit when the process stops.
    if pending == nil {
      defaults.set("Note.md", forKey: "lastFile:" + identity)
      defaults.set("Title", forKey: "newTitle:" + identity + "/Note.md")
    }
    let vault = Vault()
    vault.reopen(recent)
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.autosave == nil && !vault.conflict && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    let writer = try XCTUnwrap(vault.autosave)
    XCTAssertNil(vault.newTitle)
    XCTAssertFalse(vault.conflict)
    // The iOS provider cannot publish a case-only rename. The catalog rolls back its stage.
    let failed = occupied || refused || staged
    let expected = failed ? "Note.md" : "Title.md"
    XCTAssertEqual(vault.current?.path, expected)
    XCTAssertFalse(vault.lostAccess)
    if failed {
      let requested = try XCTUnwrap(draft["renamingTo"])
      XCTAssertTrue(vault.error?.contains(requested) == true)
    } else {
      XCTAssertNil(vault.error)
    }
    XCTAssertEqual(writer.value, "All keys")
    let saved = await writer.flush()
    XCTAssertTrue(saved)
    XCTAssertEqual(try String(contentsOf: root.appending(component: expected), encoding: .utf8), "All keys")
    if occupied { XCTAssertEqual(try String(contentsOf: target, encoding: .utf8), "Taken") }
    if pending != nil {
      XCTAssertEqual(try String(contentsOf: link, encoding: .utf8), failed ? "[[Note]]" : "[[Title]]")
    }
    let count = (occupied ? 2 : 1) + (pending == nil ? 0 : 1)
    XCTAssertEqual(try Folder(root: root).list().count, count)
    XCTAssertFalse(FileManager.default.fileExists(atPath: relocation.path))
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal("Note.md").path))
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal("Title.md").path))
  }

  func testMovedTitleJournalDoesNotRetryOnAReusedName() throws {
    let recent = try Recent.identify(root, among: [], reopening: identity)
    let moved = Autosave.journalURL(identity: identity, path: "Title.md", directory: root)
    try PrivateFiles.write(
      Autosave.Draft(expected: "Original", value: "All keys", identity: identity,
                     path: "Note.md", renamingTo: "Title.md"), to: moved)
    let draft = try XCTUnwrap(recent.titleDraft(directory: root)?.1)
    XCTAssertNil(draft.renamingTo)
    XCTAssertEqual(draft.renamedFrom, "Note.md")
    XCTAssertEqual(draft.path, "Title.md")
  }

  @MainActor func testPendingTitleFromHomeWithoutLastFile() async throws {
    try await reopenTitle(pending: "Title.md")
  }

  @MainActor func testPendingTitleAlreadyTaken() async throws {
    try await reopenTitle(pending: "Title.md", occupied: true)
  }

  @MainActor func testPendingTitleRefusedByStorage() async throws {
    try await reopenTitle(pending: String(repeating: "a", count: 260) + ".md", refused: true)
  }

  @MainActor func testStopBeforeTitleRename() async throws {
    try await reopenTitle(moved: false, applied: false)
  }

  @MainActor func testStopDuringTitleRename() async throws {
    try await reopenTitle(moved: true, applied: false)
  }

  @MainActor func testStopDuringStagedTitleRename() async throws {
    try await reopenTitle(moved: false, applied: false, staged: true)
  }

  @MainActor func testStopAfterTitleRename() async throws {
    try await reopenTitle(moved: true, applied: true)
  }
}

extension ReviewTests {
  @MainActor private func followLink(to path: String) async throws -> Vault {
    let provider = Folder(root: root)
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: identity, folder: provider)
    vault.name = "Walks"
    vault.entries = try session.entries()
    vault.openLink(.init(identity: identity, name: vault.name, path: path))
    let deadline = ContinuousClock.now + .seconds(5)
    while (vault.current == nil || vault.busy) && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.current?.path, path)
    return vault
  }

  @MainActor func testLinkRestoresNoteDraftBeforeShowingDiskVersion() async throws {
    let journal = Autosave.journalURL(identity: identity, path: "Note.md", directory: .applicationSupportDirectory)
    let draft = Autosave.Draft(expected: "Earlier", value: "My change", identity: identity, path: "Note.md")
    try PrivateFiles.write(draft, to: journal)
    let vault = try await followLink(to: "Note.md")
    XCTAssertEqual(vault.autosave?.value, "My change")
    XCTAssertTrue(vault.conflict)
    XCTAssertEqual(try Data(contentsOf: file), Data("Original".utf8))
  }

  @MainActor func testLinkRestoresUnsubmittedTaskBeforeOfferingAdd() async throws {
    let path = "Packing.todotxt"
    let list = root.appending(component: path)
    try Data("Map".utf8).write(to: list)
    let journal = Autosave.journalURL(identity: identity, path: path + "\0task", directory: .applicationSupportDirectory)
    defer { try? FileManager.default.removeItem(at: journal) }
    try TaskDraft.store(TaskDraft(value: "Ticket"), at: journal, identity: identity, path: path)
    let vault = try await followLink(to: path)
    XCTAssertTrue(vault.adding)
    XCTAssertEqual(vault.taskText, "Ticket")
    XCTAssertEqual(try TaskDraft.read(at: journal, source: vault.source)?.value, "Ticket")
    XCTAssertEqual(try Data(contentsOf: list), Data("Map".utf8))
  }
}

extension ReviewTests {
  @MainActor func testConflictRemainsPendingDuringLinkConfirmation() async throws {
    let vault = try await openNote(Folder(root: root))
    vault.linkRequest = .init(identity: identity, name: "Walks", path: "Other.md")
    let window = try showDocument(vault)
    defer { window.isHidden = true }
    try Data("Outside".utf8).write(to: file)
    vault.autosave?.edit("Mine")
    _ = await vault.autosave?.flush()
    XCTAssertTrue(vault.conflict)
    try await Task.sleep(for: .milliseconds(400))
    XCTAssertNil(window.rootViewController?.presentedViewController)
    vault.linkRequest = nil
    let alert = try await waitForAlert(window)
    XCTAssertEqual(alert.title, text(key: .conflict))
    XCTAssertEqual(vault.autosave?.value, "Mine")
    XCTAssertEqual(try Data(contentsOf: file), Data("Outside".utf8))
  }
}

extension ReviewTests {
  @MainActor func testLostAccessWaitsForLinkConfirmation() {
    let vault = Vault()
    vault.linkRequest = .init(identity: identity, name: "Walks", path: "Other.md")
    vault.lostAccess = true
    XCTAssertFalse(vault.presentLostAccess)
    vault.linkRequest = nil
    XCTAssertTrue(vault.presentLostAccess)
    vault.lostAccess = false
    XCTAssertFalse(vault.presentLostAccess)
  }
}
