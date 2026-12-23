import SwiftUI
import CryptoKit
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
  func testMirroredDrawerYieldsToScrollableContent() {
    let outline = DrawerDirection(trailing: true)
    let files = DrawerDirection(trailing: false)
    for (direction, open) in [(outline, false), (files, true)] {
      XCTAssertTrue(direction.isMovingLeft(open: open))
      XCTAssertFalse(direction.canStart(open: open, offset: 75, left: -2, right: 90))
      XCTAssertTrue(direction.canStart(open: open, offset: 90, left: -2, right: 90))
      XCTAssertFalse(direction.canStart(open: !open, offset: 5, left: -2, right: 90))
      XCTAssertTrue(direction.canStart(open: !open, offset: -2, left: -2, right: 90))
    }
    XCTAssertTrue(SlidingDrawer.opens(position: 0, velocity: outline.distance(-100), width: 300))
    XCTAssertFalse(SlidingDrawer.opens(position: 250, velocity: outline.distance(100), width: 300))
  }

  func testOutlineUsesExactRenderedHeadingPositions() throws {
    let source = "🌙\r\n\r\n# First\r\n\r\n~~~\r\n# hidden\r\n~~~\r\n\r\n## Second\r\n\r\n# First"
    let catalog = try documentationCatalog()
    let note = catalog.reader(current: "Note.md", source: source)
    let headings = note.headings
    XCTAssertEqual(headings.map(\.text), ["First", "Second", "First"])
    XCTAssertEqual(headings.map(\.level), [1, 2, 1])
    XCTAssertEqual(
      NoteRow.rows(note.blocks).compactMap { row -> UInt32? in
        if case .heading = row.block.content { return row.block.sourceStart }
        return nil
      }, headings.map(\.position))
    XCTAssertNil(currentHeading(headings: headings, position: 0))
    for (index, heading) in headings.enumerated() {
      XCTAssertEqual(currentHeading(headings: headings, position: heading.position), UInt32(index))
    }
    XCTAssertTrue(catalog.reader(current: "Note.md", source: "Body").headings.isEmpty)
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
