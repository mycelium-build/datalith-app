import SwiftUI
import XCTest

@testable import Datalith

final class AutosaveTests: XCTestCase {
  private let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
  private var file: URL { root.appending(component: "Note.md") }
  private var session: MobileVault!

  override func setUpWithError() throws {
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    session = MobileVault(provider: Folder(root: root), readOnly: false)
    try Data("Original".utf8).write(to: file)
  }

  override func tearDownWithError() throws {
    session = nil
    try FileManager.default.removeItem(at: root)
  }

  private final class SlowSave: MobileVault, @unchecked Sendable {
    let entered = DispatchSemaphore(value: 0)
    let resume = DispatchSemaphore(value: 0)
    func started() -> Bool { entered.wait(timeout: .now() + 5) == .success }
    override func save(path: String, expected: String, data: String) throws {
      entered.signal()
      guard resume.wait(timeout: .now() + 10) == .success else { throw VaultError.Unavailable }
      try super.save(path: path, expected: expected, data: data)
    }
  }

  @MainActor func testRecoveryBetweenSuccessfulAndPendingSave() async throws {
    let slow = SlowSave(provider: Folder(root: root), readOnly: false)
    session = slow
    let save = try writer()
    save.edit("first")
    let started = await Task.detached { slow.started() }.value
    XCTAssertTrue(started)
    save.edit("first and last")
    slow.resume.signal()
    let second = await Task.detached { slow.started() }.value
    XCTAssertTrue(second)
    let recovered = try writer()
    slow.resume.signal()
    _ = await save.flush()
    XCTAssertEqual(recovered.value, "first and last")
    XCTAssertEqual(recovered.expected, "first")
    XCTAssertNil(recovered.failure)
  }

  @MainActor func testDraftAfterRenamingVault() throws {
    let old = root.appending(component: "Original")
    let moved = root.appending(component: "Renamed")
    try FileManager.default.createDirectory(at: old, withIntermediateDirectories: false)
    let original = try Recent.identify(old, among: [])
    let journal = Autosave.journalURL(identity: original.id, path: "Note.md", directory: root)
    try JSONEncoder().encode(Autosave.Draft(expected: "Original", value: "Pending")).write(
      to: journal)
    try FileManager.default.moveItem(at: old, to: moved)
    let reopened = try Recent.identify(moved, among: [original])
    let save = try Autosave(
      session: session, identity: reopened.id, path: "Note.md", source: "Original", directory: root)
    XCTAssertEqual(save.value, "Pending")
    try FileManager.default.createDirectory(at: old, withIntermediateDirectories: false)
    XCTAssertNotEqual(try Recent.identify(old, among: [reopened]).id, original.id)
  }

  @MainActor func testRemovedVaultAndExplicitReconnection() throws {
    let defaults = UserDefaults.standard
    let before = defaults.data(forKey: "recents")
    defer { defaults.set(before, forKey: "recents") }
    let recent = try Recent.identify(root, among: [])
    let vault = Vault()
    vault.recents = [recent]
    vault.recents.removeAll { $0.id == recent.id }
    XCTAssertTrue(Vault().recents.isEmpty)
    let known = try JSONDecoder().decode(
      [Recent].self, from: XCTUnwrap(defaults.data(forKey: "recents")))
    XCTAssertEqual(try Recent.identify(root, among: known).id, recent.id)
    let other = root.appending(component: "Restored")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: false)
    let separate = try Recent.identify(other, among: known)
    XCTAssertNotEqual(separate.id, recent.id)
    XCTAssertEqual(try Recent.identify(other, among: known, reopening: recent.id).id, recent.id)
    XCTAssertThrowsError(try Recent.identify(other, among: [separate], reopening: recent.id))
  }

  @MainActor func testTaskConflictRefreshesAndRetriesOnlyAdditions() async throws {
    let list = root.appending(component: "List.todotxt")
    try Data("Outside\n".utf8).write(to: list)
    let vault = Vault(core: session)
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "List.todotxt" })
    vault.source = "Old\n"
    vault.save({ toggleTask(source: $0, line: 0, today: "") }) {
      XCTFail("An obsolete tick must not be replayed")
    }
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "Outside\n")
    try Data("Changed\n".utf8).write(to: list)
    vault.taskDraft = TaskDraft(value: "Added")
    var appended = false
    vault.save(retryAddition: true, { addTask(source: $0, input: "Added") }) { appended = true }
    while vault.busy { await Task.yield() }
    XCTAssertTrue(appended)
    XCTAssertEqual(vault.source, addTask(source: "Changed\n", input: "Added"))
    XCTAssertEqual(try session.readText(path: "List.todotxt"), vault.source)
    vault.taskDraft = TaskDraft(line: 0, original: "Changed", value: "Edited")
    try Data("Different\n".utf8).write(to: list)
    vault.save({ editTask(source: $0, line: 0, input: "Edited") }) { XCTFail() }
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "Different\n")
    XCTAssertEqual(vault.taskDraft, TaskDraft(value: "Edited"))
  }

  func testChooseOlderUndoWhenNewestIsBlocked() async throws {
    let second = root.appending(component: "Other.md")
    try Data("Second".utf8).write(to: second)
    let catalog = try session.openCatalog(identity: root.path)
    let deadline = ContinuousClock.now + .seconds(10)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try catalog.deleteItem(path: "Note.md")
    try catalog.deleteItem(path: "Other.md")
    try Data("Occupied".utf8).write(to: second)
    let options = try catalog.undoOptions()
    XCTAssertEqual(options.map(\.path), ["Other.md", "Note.md"])
    XCTAssertEqual(options.first?.occupiedPath, "Other.md")
    XCTAssertEqual(options.first?.obstacle, text(key: .occupiedPath) + "Other.md")
    let older = try XCTUnwrap(options.last)
    XCTAssertNil(older.obstacle)
    XCTAssertEqual(
      UndoOption(id: "1", path: "F/B", occupiedPath: nil, missingParent: "F").obstacle,
      text(key: .missingParent) + "F")
    let (path, _) = try FileOperation.restore(older.id).apply(to: session, catalog: catalog)
    XCTAssertEqual(path, older.path)
    XCTAssertEqual(try session.readText(path: older.path), "Original")
    XCTAssertEqual(try session.readText(path: "Other.md"), "Occupied")
    XCTAssertEqual(try catalog.undoOptions().first?.id, options.first?.id)
  }

  @MainActor func testRecoveryAfterWriteBeforeAcknowledgement() async throws {
    let slow = SlowSave(provider: Folder(root: root), readOnly: false)
    session = slow
    let save = try writer()
    save.edit("first")
    let started = await Task.detached { slow.started() }.value
    XCTAssertTrue(started)
    save.edit("first and last")
    try Data("first".utf8).write(to: file)
    let recovered = try writer()
    slow.resume.signal()
    slow.resume.signal()
    let saved = await save.flush()
    XCTAssertNil(recovered.failure)
    XCTAssertEqual(recovered.expected, "first")
    XCTAssertEqual(recovered.value, "first and last")
    XCTAssertTrue(saved)
    XCTAssertEqual(try session.readText(path: "Note.md"), "first and last")
  }

  private final class LostReply: MobileVault, @unchecked Sendable {
    override func save(path: String, expected: String, data: String) throws {
      try super.save(path: path, expected: expected, data: data)
      throw VaultError.Unavailable
    }
  }

  @MainActor func testLostSaveReply() async throws {
    session = LostReply(provider: Folder(root: root), readOnly: false)
    let save = try writer()
    save.edit("already written")
    let saved = await save.flush()
    XCTAssertTrue(saved)
    XCTAssertNil(save.failure)
    XCTAssertEqual(save.expected, "already written")
  }

  @MainActor func testOpenDocumentIsRereadAfterIndexing() async throws {
    let vault = Vault(core: session, identity: root.path)
    vault.current = try XCTUnwrap(try session.entries().first)
    vault.name = "Test"
    vault.source = "Before link repair"
    try Data("After link repair".utf8).write(to: file)
    vault.foreground()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.indexState, .ready)
    XCTAssertEqual(vault.source, "After link repair")
  }

  @MainActor func testStaleTickCannotChangeAnotherRow() async throws {
    let list = root.appending(component: "List.todotxt")
    let latest = "Inserted\nOriginal\n"
    try Data(latest.utf8).write(to: list)
    let vault = Vault(core: session)
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "List.todotxt" })
    vault.source = latest
    vault.tick(line: 0, rendered: "Original\n") { XCTFail("Stale tick accepted") }
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), latest)
    var ticked = false
    vault.tick(line: 1, rendered: latest) { ticked = true }
    while vault.busy { await Task.yield() }
    XCTAssertTrue(ticked)
    XCTAssertEqual(try session.readText(path: "List.todotxt"), vault.source)
    XCTAssertTrue(vault.source.hasPrefix("Inserted\n"))
    XCTAssertNotEqual(vault.source, latest)
  }

  private final class Notices: MobileCatalog, @unchecked Sendable {
    var pending = [["Old", "New", "Link"], ["From", "To"]]
    var received = [[String]]()
    var active = false

    override func pendingRelocation() throws -> [String] { pending.first ?? [] }
    override func acknowledgeRelocation(paths: [String]) throws -> Bool {
      received.append(paths)
      guard !active, pending.first == paths else { return false }
      pending.removeFirst()
      return true
    }
  }

  func testAcknowledgeOnlyDisplayedRelocation() throws {
    let index = Notices(noHandle: .init())
    let shown = try index.pendingRelocation()
    let next = try index.nextRelocation(after: shown)
    XCTAssertEqual(index.received, [shown])
    XCTAssertEqual(next, ["From", "To"])
    index.active = true
    XCTAssertEqual(try index.nextRelocation(after: next), [])
    XCTAssertEqual(index.pending.first, next)
    index.pending = [["Changed", "Again"]]
    XCTAssertEqual(try index.nextRelocation(after: next), ["Changed", "Again"])
    XCTAssertEqual(index.received, [shown, next, next])
  }

  private final class NoCopies: MobileVault, @unchecked Sendable {
    override func saveCopy(path: String, data: String) throws -> String {
      throw VaultError.Unavailable
    }
  }

  @MainActor func testFailedCopyKeepsDraftUntilExportOrConfirmedDiscard() async throws {
    session = NoCopies(provider: Folder(root: root), readOnly: false)
    let vault = Vault(core: session)
    vault.current = try XCTUnwrap(try session.entries().first)
    let save = try writer()
    try Data("Outside".utf8).write(to: file)
    save.edit("Latest 👋")
    _ = await save.flush()
    vault.autosave = save
    vault.editing = true
    for keep in [true, false] {
      vault.resolveConflict(keep: keep)
      while vault.busy { await Task.yield() }
      XCTAssertTrue(vault.copyFailed)
      XCTAssertTrue(vault.editing)
      XCTAssertEqual(try writer().value, "Latest 👋")
    }
    XCTAssertEqual(try session.readText(path: "Note.md"), "Outside")
    vault.finishConflict(matching: Data("earlier".utf8))
    XCTAssertTrue(vault.editing)
    XCTAssertEqual(try writer().value, "Latest 👋")
    vault.finishConflict(matching: Data("Latest 👋".utf8))
    while vault.busy { await Task.yield() }
    XCTAssertFalse(vault.editing)
    XCTAssertNil(vault.autosave)
    XCTAssertEqual(vault.source, "Outside")
    XCTAssertEqual(try writer().value, "Outside")
  }

  func testOnlyRecordedUnchangedStagesAreRemovedOnOpen() throws {
    let folder = root.appending(component: "Nested")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    let record = root.appending(component: "private-stage.json")
    let untracked = folder.appending(component: ".datalith-ABCDEF")
    try Data("user".utf8).write(to: untracked)
    let stage = folder.appending(component: ".datalith-123ABC")
    for mode in ["empty", "partial", "complete", "changed", "replaced", "symlink"] {
      let bytes = Data("complete".utf8)
      try bytes.write(to: stage)
      let handle = try FileHandle(forWritingTo: stage)
      let token = try Folder.Stage(
        path: "Nested/Note.md", name: stage.lastPathComponent,
        descriptor: handle.fileDescriptor, bytes: bytes)
      try JSONEncoder().encode(token).write(to: record)
      try handle.close()
      switch mode {
      case "empty": try Data().write(to: stage)
      case "partial": try Data("comp".utf8).write(to: stage)
      case "changed": try Data("different".utf8).write(to: stage)
      case "replaced": try bytes.write(to: stage, options: .atomic)
      case "symlink":
        try FileManager.default.removeItem(at: stage)
        try FileManager.default.createSymbolicLink(at: stage, withDestinationURL: untracked)
      default: break
      }
      _ = Folder(root: root, stageRecord: record)
      let keep = ["changed", "replaced", "symlink"].contains(mode)
      XCTAssertEqual(FileManager.default.fileExists(atPath: stage.path), keep, mode)
      XCTAssertEqual(try Data(contentsOf: untracked), Data("user".utf8))
      if keep { try FileManager.default.removeItem(at: stage) }
    }
    let provider = Folder(root: root, stageRecord: record)
    try provider.create(path: "Nested/Note.md", folder: false, data: Data("final".utf8))
    XCTAssertEqual(try provider.read(path: "Nested/Note.md"), Data("final".utf8))
    XCTAssertFalse(FileManager.default.fileExists(atPath: record.path))
  }

  func testRevisionChangesWithRestoredDatesAndSameSize() async throws {
    let date = Date(timeIntervalSince1970: 1_700_000_000)
    let folder = Folder(root: root)
    func version() throws -> DocumentInfo {
      try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: file.path)
      let info = try XCTUnwrap(try folder.list().first { $0.path == "Note.md" })
      XCTAssertEqual(info.sizeBytes, 8)
      XCTAssertEqual(info.modifiedNs, 1_700_000_000_000_000_000)
      XCTAssertNotNil(info.revision)
      XCTAssertEqual(try folder.list().first?.revision, info.revision)
      return info
    }
    var previous = try version()
    let catalog = try session.openCatalog(identity: root.path)
    let deadline = ContinuousClock.now + .seconds(20)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(catalog.state(), .ready)
    for value in ["Replaced", "Notebook", "Newframe"] {
      let bytes = Data(value.utf8)
      switch value {
      case "Replaced": try bytes.write(to: file)
      case "Notebook":
        let handle = try FileHandle(forWritingTo: file)
        try handle.write(contentsOf: bytes)
        try handle.close()
      default: try bytes.write(to: file, options: .atomic)
      }
      let next = try version()
      XCTAssertNotEqual(previous.revision, next.revision)
      previous = next
      try catalog.refresh()
      XCTAssertEqual(try catalog.search(query: value).first?.item.path, "Note.md")
    }
    let unavailable = Folder(root: root, available: { _ in false })
    XCTAssertNil(try unavailable.list().first?.revision)
  }

  private final class InterruptedSave: MobileVault, @unchecked Sendable {
    var step = 2
    var written = false
    private var writes = 0

    override func save(path: String, expected: String, data: String) throws {
      writes += 1
      if writes != step || written { try super.save(path: path, expected: expected, data: data) }
      if writes == step { throw VaultError.Unavailable }
    }
  }

  @MainActor func testFailedReturnThenKeyBeforeFieldRefresh() async throws {
    let path = "List.todotxt"
    let id = UUID().uuidString
    let list = root.appending(component: path)
    try Data().write(to: list)
    let folder = Folder(root: root)
    let core = InterruptedSave(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: id, folder: folder)
    vault.current = try XCTUnwrap(try core.entries().first { $0.path == path })
    vault.taskDraft = TaskDraft()
    defer { vault.taskDraft = nil }

    let host = UIHostingController(rootView: Document().environment(vault).environment(Typography()))
    let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
    let window = UIWindow(windowScene: scene)
    window.rootViewController = host
    window.isHidden = false
    window.layoutIfNeeded()
    host.view.layoutIfNeeded()
    func findField(_ view: UIView) -> UITextField? {
      if let field = view as? UITextField { return field }
      return view.subviews.lazy.compactMap(findField).first
    }
    let rendered = try XCTUnwrap(findField(host.view))
    // Dispatch UIKit events through the real coordinator, keeping the input
    // buffer independent of SwiftUI until we explicitly read the rendered view.
    let field = UITextField()
    let coordinator = try XCTUnwrap(rendered.delegate)
    field.delegate = coordinator
    let change = try XCTUnwrap(rendered.actions(forTarget: coordinator, forControlEvent: .editingChanged)?.first)
    field.addTarget(coordinator, action: NSSelectorFromString(change), for: .editingChanged)
    window.isHidden = true
    defer { window.rootViewController = nil }
    func submit(_ value: String) {
      field.text = value
      XCTAssertEqual(field.delegate?.textFieldShouldReturn?(field), false)
      XCTAssertEqual(field.text, "")
    }
    submit("Pain")
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "Pain\n")
    submit("Lait")
    field.text = "Be"
    field.sendActions(for: .editingChanged)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.failedSave, 1)
    XCTAssertEqual(field.text, "Be")
    field.text = "Beu"
    field.sendActions(for: .editingChanged)
    host.view.layoutIfNeeded()
    XCTAssertEqual(field.text, "Beu")
    XCTAssertEqual(rendered.text, "Beu")
    let recent = Recent(id: id, name: "", location: "", bookmark: Data())
    XCTAssertEqual(try recent.drafts().first?.value, "Lait\nBeu")
    submit("Beurre")
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try String(contentsOf: list, encoding: .utf8), "Pain\nLait\nBeurre\n")
  }

  @MainActor func testEveryQueuedTaskSurvivesFailureAndRestart() async throws {
    let path = "List.todotxt"
    let list = root.appending(component: path)
    let folder = Folder(root: root)
    let tasks = ["Pain", "Lait", "Beurre"]
    for step in 1...3 {
      for written in [false, true] {
        let id = UUID().uuidString
        let journal = Autosave.journalURL(
          identity: id, path: path + "\0task", directory: .applicationSupportDirectory)
        defer { try? FileManager.default.removeItem(at: journal) }
        let initial = "Pain\r\n"
        try Data(initial.utf8).write(to: list)
        let core = InterruptedSave(provider: folder, readOnly: false)
        core.step = step
        core.written = written
        let entry = try XCTUnwrap(try core.entries().first { $0.path == path })
        let vault = Vault(core: core, identity: id, folder: folder)
        vault.current = entry
        vault.source = initial
        vault.taskDraft = TaskDraft()
        for task in tasks {
          vault.taskText = task
          vault.taskDraft?.submit()
          vault.saveSubmitted()
        }
        while vault.busy { await Task.yield() }
        XCTAssertEqual(vault.failedSave, 1)
        XCTAssertTrue(vault.taskDraft?.hasInput == true)
        XCTAssertFalse(vault.canOpenDrawer)
        let expected = tasks.prefix(written ? step : step - 1).map { $0 + "\r\n" }.joined()
        XCTAssertEqual(try core.readText(path: path), initial + expected)
        let pending = try XCTUnwrap(TaskDraft.read(at: journal, source: vault.source))
        XCTAssertEqual(pending.queued, Array(tasks.dropFirst(step - 1)))
        XCTAssertEqual(pending.value, "")
        vault.taskText = "Thé"
        vault.close()

        let reopened = Vault(core: session, identity: id, folder: folder)
        reopened.select(entry)
        let deadline = ContinuousClock.now + .seconds(5)
        while (reopened.current == nil || reopened.busy) && ContinuousClock.now < deadline {
          await Task.yield()
        }
        XCTAssertEqual(reopened.taskText, "Thé")
        XCTAssertEqual(reopened.taskDraft?.queued, [])
        XCTAssertEqual(try session.readText(path: path), initial + "Pain\r\nLait\r\nBeurre\r\n")
        XCTAssertEqual(try TaskDraft.read(at: journal, source: reopened.source)?.value, "Thé")
        reopened.taskText = ""
        XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
      }
    }
  }

  @MainActor func testQueuedReturnBeforeWriterStartsAndLegacyDraft() async throws {
    let path = "List.todotxt"
    let list = root.appending(component: path)
    try Data("Pain\n".utf8).write(to: list)
    let id = UUID().uuidString
    let journal = Autosave.journalURL(
      identity: id, path: path + "\0task", directory: .applicationSupportDirectory)
    defer { try? FileManager.default.removeItem(at: journal) }
    try TaskDraft.store(TaskDraft(value: "Pain\nLait\nBeu"), at: journal)
    let draft = try XCTUnwrap(TaskDraft.read(at: journal, source: "Pain\n"))
    XCTAssertEqual(draft.queued, ["Pain", "Lait"])
    XCTAssertEqual(draft.value, "Beu")
    let entry = try XCTUnwrap(try session.entries().first { $0.path == path })
    let vault = Vault(core: session, identity: id, folder: Folder(root: root))
    vault.current = entry
    vault.taskDraft = draft
    vault.taskText = "Beurre"
    vault.taskDraft?.submit()
    vault.close()

    let restored = Vault(core: session, identity: id, folder: Folder(root: root))
    restored.select(entry)
    let deadline = ContinuousClock.now + .seconds(5)
    while (restored.current == nil || restored.busy) && ContinuousClock.now < deadline {
      await Task.yield()
    }
    XCTAssertEqual(try session.readText(path: path), "Pain\nPain\nLait\nBeurre\n")
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
  }

  func testTaskDraftRecovery() throws {
    let url = root.appending(component: "task.draft")
    let edit = TaskDraft(line: 1, original: "Train", value: "Train de nuit")
    let addition = TaskDraft(value: edit.value)
    try TaskDraft.store(addition, at: url)
    XCTAssertEqual(try TaskDraft.read(at: url, source: ""), addition)
    try TaskDraft.store(edit, at: url)
    XCTAssertEqual(try TaskDraft.read(at: url, source: "Billets\n  Train"), edit)
    XCTAssertEqual(try TaskDraft.read(at: url, source: "Billets\nAvion"), addition)
    try TaskDraft.store(nil, at: url)
    XCTAssertNil(try TaskDraft.read(at: url, source: "Billets\nTrain"))
  }

  @MainActor func testTitleToBodyKeepsTextAndRestoresSentenceContext() throws {
    let save = try writer()
    let vault = Vault()
    vault.newTitle = "Morning walk"
    let editor = SourceEditor(document: save, note: true, vault: vault)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    XCTAssertEqual(view.returnKeyType, .next)
    coordinator.showBody(view)
    XCTAssertEqual(view.autocapitalizationType, .sentences)
    XCTAssertEqual(view.returnKeyType, .default)
    XCTAssertEqual(view.selectedRange, NSRange(location: 0, length: 0))
    XCTAssertEqual(view.text, save.value)
    XCTAssertEqual(view.autocorrectionType, .default)
  }

  @MainActor func testSourceKeyboardTraits() throws {
    for note in [true, false] {
      let editor = SourceEditor(document: try writer(), note: note)
      let view = editor.makeTextView(coordinator: editor.makeCoordinator())
      XCTAssertEqual(view.smartQuotesType, .no)
      XCTAssertEqual(view.smartDashesType, .no)
      XCTAssertEqual(view.smartInsertDeleteType, .no)
      XCTAssertEqual(view.autocorrectionType, .default)
      XCTAssertEqual(view.inlinePredictionType, .default)
    }
  }

  @MainActor func testMarkedTextAtCaretAndComposition() async throws {
    let save = try writer()
    let editor = SourceEditor(document: save, note: true)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    view.text = "👋 journ!"
    view.selectedRange = NSRange(location: 8, length: 0)
    coordinator.textViewDidChange(view)
    view.setMarkedText("ée", selectedRange: NSRange(location: 0, length: 0))
    coordinator.textViewDidChange(view)
    XCTAssertEqual(view.text, "👋 journée!")
    XCTAssertEqual(save.value, "👋 journ!")
    XCTAssertEqual(view.selectedRange.location, 8)
    view.setMarkedText("に", selectedRange: NSRange(location: 1, length: 0))
    coordinator.textViewDidChange(view)
    XCTAssertEqual(save.value, "👋 journに!")
    view.unmarkText()
    view.insertText("é")
    XCTAssertEqual(save.value, "👋 journにé!")
    let flushed = await save.flush()
    XCTAssertTrue(flushed)
  }

  func testCatalogTimings() async throws {
    for number in 1..<2000 {
      let value =
        "Orchid № \(number)\n\n" + String(repeating: "A paragraph of ordinary text. ", count: 16)
      try Data(value.utf8).write(to: root.appending(component: "\(number).md"))
    }
    let start = ContinuousClock.now
    let index = try session.openCatalog(identity: root.path)
    func ready(_ index: MobileCatalog) async throws {
      let deadline = ContinuousClock.now + .seconds(90)
      while index.state() == .loading && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(10))
      }
      XCTAssertEqual(index.state(), .ready)
    }
    try await ready(index)
    let opened = ContinuousClock.now
    try index.refresh()
    try await ready(index)
    let refreshed = ContinuousClock.now
    let hits = try index.search(query: "Orchid")
    let searched = ContinuousClock.now
    XCTAssertFalse(hits.isEmpty)
    let reopened = try session.openCatalog(identity: root.path)
    try await ready(reopened)
    let finished = ContinuousClock.now
    XCTAssertFalse(try reopened.search(query: "Orchid").isEmpty)
    print("timings: reopen \(finished - searched)")
    print(
      "timings: open \(opened - start) refresh \(refreshed - opened) search \(searched - refreshed)"
    )
  }

  @MainActor func testGuardedSaveDuringInitialIndexing() async throws {
    let catalog = try session.openCatalog(identity: root.path)
    let save = try writer()
    save.edit("Croissant")
    let success = await save.flush()
    XCTAssertTrue(success)
    let deadline = ContinuousClock.now + .seconds(10)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(catalog.state(), .ready)
    XCTAssertEqual(try catalog.search(query: "Croissant").first?.item.path, "Note.md")
    XCTAssertEqual(try session.readText(path: "Note.md"), "Croissant")
  }

  @MainActor private func writer() throws -> Autosave {
    try Autosave(
      session: session, identity: root.path, path: "Note.md",
      source: String(contentsOf: file, encoding: .utf8), directory: root)
  }

  @MainActor func testAutosaveAndRecoveryBeforeWorkerStarts() async throws {
    let save = try writer()
    save.edit("first")
    save.edit("last 👋\r\nCafe\u{301}")
    let recovered = try writer()
    XCTAssertEqual(recovered.value, save.value)
    let success = await save.flush()
    XCTAssertTrue(success)
    XCTAssertEqual(try Data(contentsOf: file), Data(save.value.utf8))
  }

  @MainActor func testMissingOriginalRecoversDraftWithoutRecreatingIt() async throws {
    let save = try writer()
    try FileManager.default.removeItem(at: file)
    save.edit("Recovered")
    let success = await save.flush()
    XCTAssertFalse(success)
    XCTAssertEqual(save.failure, .Conflict)
    let recovered = try Autosave(
      session: session, identity: root.path, path: "Note.md", source: "", missing: true,
      directory: root)
    XCTAssertEqual(recovered.value, "Recovered")
    XCTAssertEqual(recovered.failure, .Conflict)
    XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
    let copy = try await recovered.copy()
    XCTAssertEqual(try session.readText(path: copy), "Recovered")
  }

  @MainActor func testReloadKeepsLastWordsInAVisibleCopy() async throws {
    let save = try writer()
    try Data("external".utf8).write(to: file)
    save.edit("last words")
    _ = await save.flush()
    XCTAssertEqual(save.failure, .Conflict)
    let latest = try await save.reload()
    XCTAssertEqual(latest, "external")
    let copy = try XCTUnwrap(try session.entries().first { $0.readable && $0.path != "Note.md" })
    XCTAssertEqual(try session.readText(path: copy.path), "last words")
    XCTAssertEqual(try writer().value, "external")
  }

  @MainActor func testExternalChangePreservesBothVersions() async throws {
    let save = try writer()
    try Data("external".utf8).write(to: file)
    save.edit("mine")
    let success = await save.flush()
    XCTAssertFalse(success)
    XCTAssertEqual(save.failure, .Conflict)
    let recovered = try writer()
    XCTAssertEqual(recovered.value, "mine")
    XCTAssertEqual(recovered.failure, .Conflict)
    let copy = try await recovered.copy()
    XCTAssertNotEqual(copy, "Note.md")
    XCTAssertEqual(try session.readText(path: copy), "mine")
    XCTAssertEqual(try session.readText(path: "Note.md"), "external")
    XCTAssertEqual(try writer().value, "external")
  }
}

extension AutosaveTests {
  private final class Cloud: @unchecked Sendable {
    private let lock = NSLock()
    private var item = CloudItem(status: .notDownloaded)
    private var requests = 0
    var state: CloudItem {
      get { lock.withLock { item } }
      set { lock.withLock { item = newValue } }
    }
    var requested: Bool { lock.withLock { requests > 0 } }
    func folder(_ root: URL) -> Folder {
      Folder(
        root: root, cloud: { _ in self.state },
        requestDownload: { _ in
          self.lock.withLock { self.requests += 1 }
        })
    }
  }

  func testCloudMetadataRequiresCurrentUnconflictedCopy() throws {
    let cloud = Cloud()
    let provider = cloud.folder(root)
    func entry() throws -> DocumentInfo {
      try XCTUnwrap(provider.list().first { $0.path == "Note.md" })
    }
    XCTAssertFalse(try entry().available)
    XCTAssertThrowsError(try provider.read(path: "Note.md"))
    XCTAssertFalse(cloud.requested)
    cloud.state = CloudItem(status: .downloaded, conflicts: false, size: 8, modified: .now)
    XCTAssertTrue(try entry().available)
    XCTAssertTrue(cloud.requested)
    XCTAssertEqual(try provider.read(path: "Note.md"), Data("Original".utf8))
    XCTAssertThrowsError(
      try provider.write(path: "Note.md", expected: Data("Original".utf8), data: Data()))
    XCTAssertNil(try entry().revision)
    XCTAssertFalse(try entry().weakMetadata)
    cloud.state.status = .current
    XCTAssertTrue(try entry().weakMetadata)
    XCTAssertNil(try entry().revision)
    cloud.state.conflicts = true
    XCTAssertFalse(try entry().weakMetadata)
    XCTAssertThrowsError(
      try provider.write(path: "Note.md", expected: Data("Original".utf8), data: Data()))
    cloud.state.conflicts = false
    cloud.state.modified = nil
    XCTAssertFalse(try entry().weakMetadata)
    cloud.state.modified = .now
    cloud.state.size = nil
    XCTAssertFalse(try entry().weakMetadata)
  }

  @MainActor func testCloudDownloadRefreshesReading() async throws {
    let cloud = Cloud()
    cloud.state = CloudItem(status: .downloaded)
    let provider = cloud.folder(root)
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: root.path)
    let entry = try XCTUnwrap(try session.entries().first)
    vault.entries = [entry]
    vault.current = entry
    vault.source = try session.readText(path: entry.path)
    XCTAssertEqual(vault.source, "Original")
    vault.observeDownload(entry, provider: provider, session: session)
    try Data("Current".utf8).write(to: file)
    cloud.state.status = .current
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.source != "Current", ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.source, "Current")
  }

  @MainActor func testNewVersionArrivesBeforeTyping() async throws {
    let save = try writer()
    try Data("External".utf8).write(to: file)
    try await save.checkDownloadedVersion()
    XCTAssertEqual(save.failure, .Conflict)
    save.edit("My changes")
    let flushed = await save.flush()
    XCTAssertFalse(flushed)
    XCTAssertEqual(try writer().value, "My changes")
    XCTAssertEqual(try session.readText(path: "Note.md"), "External")
  }

  @MainActor func testCloudDownloadDuringAutosave() async throws {
    for changed in [false, true] {
      let cloud = Cloud()
      cloud.state = CloudItem(status: .downloaded)
      let provider = cloud.folder(root)
      session = MobileVault(provider: provider, readOnly: false)
      let save = try writer()
      save.folder = provider
      let previous = save.expected
      let next = previous + " draft"
      save.edit(next)
      let deadline = ContinuousClock.now + .seconds(5)
      while !cloud.requested, ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(10))
      }
      XCTAssertTrue(cloud.requested)
      XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), previous)
      if changed { try Data("External".utf8).write(to: file) }
      cloud.state.status = .current
      let saved = await save.flush()
      XCTAssertEqual(saved, !changed)
      XCTAssertEqual(save.value, next)
      XCTAssertEqual(try session.readText(path: "Note.md"), changed ? "External" : next)
      if changed {
        XCTAssertEqual(save.failure, .Conflict)
        XCTAssertEqual(try writer().value, next)
      }
    }
  }
}

extension AutosaveTests {
  @MainActor func testEditorTransformsAndUndo() async throws {
    let save = try writer()
    let editor = SourceEditor(document: save, note: true)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    let window = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first)
    window.addSubview(view)
    defer { view.removeFromSuperview() }
    view.frame = window.bounds
    view.selectedRange = NSRange(location: 0, length: 8)
    coordinator.perform(.bold, in: view)
    XCTAssertEqual(view.text, "**Original**")
    XCTAssertEqual(save.value, view.text)
    coordinator.perform(.undo, in: view)
    XCTAssertEqual(view.text, "Original")
    coordinator.perform(.redo, in: view)
    XCTAssertEqual(view.text, "**Original**")
    let list = "- 🍋\n- parent\n    - child\n- next"
    view.text = list
    view.selectedRange = NSRange(location: 7, length: 0)
    coordinator.perform(.indent, in: view)
    XCTAssertEqual(view.text, "- 🍋\n    - parent\n        - child\n- next")
    coordinator.perform(.undo, in: view)
    XCTAssertEqual(view.text, list)
    let end = NSRange(location: list.utf16.count, length: 0)
    view.selectedRange = end
    XCTAssertFalse(coordinator.textView(view, shouldChangeTextIn: end, replacementText: "\n"))
    XCTAssertEqual(view.text, list + "\n- ")
    let success = await save.flush()
    XCTAssertTrue(success)
    XCTAssertEqual(try session.readText(path: "Note.md"), list + "\n- ")
  }
}

extension AutosaveTests {
  @MainActor func testReadingAnchorSurvivesIntermediateWidths() {
    let place = NotePosition()
    let page = PagePlace()
    var scroll = ScrollPosition(idType: UInt64.self)
    let viewport = CGRect(x: 0, y: 30, width: 360, height: 640)
    func resize(_ width: CGFloat, rowY: CGFloat) {
      let block = ReadingBlock(frame: CGRect(x: 0, y: rowY, width: width, height: 60), lines: [:])
      place.layout([14: block], page: page, tasks: false, viewport: viewport, scroll: &scroll)
    }
    place.scrollY = 250
    resize(320, rowY: 240)
    resize(620, rowY: 120)
    XCTAssertEqual(place.requestedY, 130)
    place.scrollY = 180
    place.remember(page, viewport: viewport)
    resize(320, rowY: 240)
    XCTAssertEqual(place.requestedY, 250)
    XCTAssertEqual(page.spot?.inset, -10)
  }

  @MainActor func testAnchorBySourcePositionInRepeatedParagraphs() throws {
    let source = (0..<40).map { "## Section \($0)\n\n🍋 The same paragraph over and over again.\n\n" }.joined()
    let catalog = try documentationCatalog()
    let blocks = catalog.reader(current: "Note.md", source: source).blocks
    let repeated = blocks.filter { if case .paragraph = $0.content { return true }; return false }
    XCTAssertEqual(repeated.count, 40)
    let save = try writer()
    let editor = SourceEditor(document: save, note: true)
    let coordinator = editor.makeCoordinator()
    coordinator.blocks = blocks
    let view = editor.makeTextView(coordinator: coordinator)
    let window = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first)
    window.addSubview(view)
    defer { view.removeFromSuperview() }
    view.frame = CGRect(x: 0, y: 80, width: 360, height: 380)
    view.text = source
    for size in [UIContentSizeCategory.large, .accessibilityExtraExtraExtraLarge] {
      let font = UIFont.preferredFont(forTextStyle: .body, compatibleWith: UITraitCollection(preferredContentSizeCategory: size))
      view.font = font
      view.layoutIfNeeded()
      for n in stride(from: 2, to: 39, by: 4) {
        let target = NoteAnchor(offset: Int(repeated[n].sourceStart), y: CGFloat(100 + n * 2))
        view.selectedRange = NSRange(location: target.offset, length: 0)
        SourceEditor.Coordinator.align(view, anchor: target)
        let actual = try XCTUnwrap(coordinator.readingAnchor(view))
        XCTAssertEqual(actual.offset, target.offset)
        XCTAssertLessThan(abs(actual.y - target.y), font.lineHeight)
        XCTAssertTrue(view.text.utf8.elementsEqual(source.utf8))
      }
    }
  }
}

extension AutosaveTests {
  private final class SlowDocument: DocumentProvider, @unchecked Sendable {
    let base: Folder
    init(_ root: URL) { base = Folder(root: root) }
    let started = DispatchSemaphore(value: 0)
    func hasStarted() -> Bool { started.wait(timeout: .now() + 10) == .success }
    let resume = DispatchSemaphore(value: 0)
    func list() throws -> [DocumentInfo] { try base.list() }
    func read(path: String) throws -> Data {
      if path == "Slow.md" {
        started.signal()
        guard resume.wait(timeout: .now() + 15) == .success else { throw VaultError.Unavailable }
      }
      return try base.read(path: path)
    }
    func write(path: String, expected: Data, data: Data) throws {
      try base.write(path: path, expected: expected, data: data)
    }
    func create(path: String, folder: Bool, data: Data) throws {
      try base.create(path: path, folder: folder, data: data)
    }
    func rename(from: String, to: String) throws { try base.rename(from: from, to: to) }
    func delete(path: String, expected: Data?) throws { try base.delete(path: path, expected: expected) }
  }

  @MainActor func testReturnAndDraftDoNotWaitForUnrelatedBody() async throws {
    let slow = SlowDocument(root)
    try Data("Wait".utf8).write(to: root.appending(component: "Slow.md"))
    session = MobileVault(provider: slow, readOnly: false)
    let vault = Vault(core: session, identity: root.path)
    let entry = try XCTUnwrap(try session.entries().first { $0.path == "Note.md" })
    vault.current = entry
    vault.source = "Old"
    vault.name = "Temporary"
    vault.foreground()
    defer { slow.resume.signal() }
    let started = await Task.detached { slow.hasStarted() }.value
    XCTAssertTrue(started)
    XCTAssertEqual(vault.source, "Original")
    let journal = Autosave.journalURL(identity: root.path, path: entry.path, directory: .applicationSupportDirectory)
    defer { try? FileManager.default.removeItem(at: journal) }
    try JSONEncoder().encode(Autosave.Draft(expected: "Original", value: "Draft")).write(to: journal)
    vault.current = nil
    vault.select(entry)
    let deadline = ContinuousClock.now + .seconds(2)
    while vault.current == nil, ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.current, entry)
    XCTAssertEqual(vault.indexState, .loading)
    slow.resume.signal()
    while vault.indexState == .loading { try await Task.sleep(for: .milliseconds(10)) }
  }
}

extension AutosaveTests {
  func testStaleRenameAndPlaceholderCannotMutate() throws {
    let cloud = Cloud()
    let provider = cloud.folder(root)
    for status in [URLUbiquitousItemDownloadingStatus.downloaded, .notDownloaded] {
      cloud.state.status = status
      XCTAssertThrowsError(try provider.rename(from: "Note.md", to: "Moved.md"))
      XCTAssertThrowsError(try provider.delete(path: "Note.md", expected: Data("Original".utf8)))
      XCTAssertEqual(try Data(contentsOf: file), Data("Original".utf8))
    }
    cloud.state.status = .current
    try provider.rename(from: "Note.md", to: "Moved.md")
    XCTAssertEqual(try provider.read(path: "Moved.md"), Data("Original".utf8))
  }
}

extension AutosaveTests {
  @MainActor func testCancelCloudOperationAndEditOnlyCurrentVersion() async throws {
    let cloud = Cloud()
    cloud.state.status = .downloaded
    let provider = cloud.folder(root)
    let session = MobileVault(provider: provider, readOnly: false)
    let vault = Vault(core: session, identity: root.path, folder: provider)
    let entry = try XCTUnwrap(try session.entries().first)
    vault.current = entry
    vault.source = "Original"
    vault.beginEditing()
    let deadline = ContinuousClock.now + .seconds(5)
    while vault.downloading == nil, ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.downloading, "Note.md")
    XCTAssertFalse(vault.editing)
    vault.cancelDownload()
    while vault.busy { await Task.yield() }
    XCTAssertFalse(vault.editing)
    XCTAssertNil(vault.downloading)
    vault.save({ _ in "Wrong" }) { XCTFail("Cancelled write") }
    while vault.downloading == nil, ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(vault.downloading, "Note.md")
    vault.cancelDownload()
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: entry.path), "Original")
    vault.beginEditing()
    while vault.downloading == nil, ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try Data("From the Mac".utf8).write(to: file)
    cloud.state.status = .current
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.autosave?.expected, "From the Mac")
  }
}

extension AutosaveTests {
  @MainActor func testReconnectionDistinguishesCopiesWithIdenticalNamesAndParents() throws {
    let folders = ["First", "Second"].map { root.appending(path: $0 + "/Shared/Vault") }
    for folder in folders {
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }
    let old = try Recent.identify(folders[0], among: [])
    let picked = try Recent.identify(folders[1], among: [])
    XCTAssertEqual(old.name, picked.name)
    XCTAssertNotEqual(old.displayLocation, picked.displayLocation)
    XCTAssertTrue(old.displayLocation.contains("First"))
    XCTAssertTrue(picked.displayLocation.contains("Second"))
  }
}

extension AutosaveTests {
  func testPublicationReservesStageNameBeforeCreatingAnyFile() throws {
    let dir = root.appending(component: "Temporary")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    let date = Date(timeIntervalSince1970: 1_700_000_000)
    try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: dir.path)
    let provider = Folder(root: root, stageRecord: root.appending(path: "Absent/record"))
    XCTAssertThrowsError(try provider.create(path: "Temporary/Note.md", folder: false, data: Data("A".utf8)))
    XCTAssertEqual(try dir.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate, date)
    XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: dir.path).isEmpty)
  }
}

extension AutosaveTests {
  func testInterruptedBetweenStageCreationAndInodeCheckpoint() throws {
    let record = root.appending(component: "record")
    for content in ["", "not written by this operation"] {
      let reservation = try Folder.Stage(reserving: "Note.md", parent: root)
      try JSONEncoder().encode(reservation).write(to: record)
      let file = root.appending(component: reservation.name)
      try Data(content.utf8).write(to: file)
      _ = Folder(root: root, stageRecord: record)
      XCTAssertEqual(FileManager.default.fileExists(atPath: file.path), !content.isEmpty)
    }
  }
}

extension AutosaveTests {
  func testReconnectHiddenCopyAndTwoHistoriesForSameLocation() throws {
    let restored = root.appending(component: "Restored")
    try FileManager.default.createDirectory(at: restored, withIntermediateDirectories: false)
    let old = try Recent.identify(root, among: [])
    var second = try Recent.identify(restored, among: [])
    XCTAssertThrowsError(try Recent.identify(restored, among: [second, old], reopening: old.id))
    second.hidden = true
    let linked = try Recent.identify(restored, among: [second, old], reopening: old.id)
    XCTAssertEqual(linked.id, old.id)
    second.hidden = false
    XCTAssertEqual(try Recent.identify(restored, among: [second, linked], reopening: old.id).id, old.id)
    XCTAssertEqual(try Recent.identify(restored, among: [linked, second], reopening: second.id).id, second.id)
    XCTAssertEqual(try Recent.identify(restored, among: [second, linked]).id, second.id)
  }
}

extension AutosaveTests {
  func testReconnectOnlyHidesAnEmptyVisibleHistory() throws {
    let other = root.appending(component: "Restored")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: false)
    let previous = try Recent.identify(root, among: [])
    let recent = try Recent.identify(other, among: [])
    let known = [previous, recent]
    let draft = Autosave.journalURL(identity: recent.id, path: "Gone.todotxt\0task", directory: root)
    func reconnect() throws -> Recent {
      try Recent.identify(other, among: known, reopening: previous.id) { id in
        (try? Recent.hasDraft(identity: id, known: known, directory: root)) == false
      }
    }
    try TaskDraft.store(TaskDraft(value: "Recovered"), at: draft, identity: recent.id)
    XCTAssertThrowsError(try reconnect())
    XCTAssertEqual(try TaskDraft.read(at: draft, source: "")?.value, "Recovered")
    try TaskDraft.store(nil, at: draft)
    let journal = Autosave.journalURL(identity: previous.id, path: "Note.md", directory: root)
    let note = Autosave.Draft(expected: "Original", value: "Not saved", identity: previous.id)
    try JSONEncoder().encode(note).write(to: journal)
    XCTAssertEqual(try reconnect().id, previous.id)
    XCTAssertTrue(try Recent.hasDraft(identity: previous.id, known: known, directory: root))
    XCTAssertEqual(try JSONDecoder().decode(Autosave.Draft.self, from: Data(contentsOf: journal)).value, note.value)
  }
}

extension AutosaveTests {
  func testReconnectRequiresNoRecoveryOrUndoCopies() async throws {
    let other = root.appending(component: "Restored")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: false)
    let old = try Recent.identify(other, among: [])
    let recent = try Recent.identify(root, among: [])
    let known = [old, recent]
    let (linked, hidden) = try await Recent.reconnect(root, among: known, reopening: old.id, directory: root)
    XCTAssertEqual(hidden, [recent.id])
    XCTAssertEqual(linked.id, old.id)
    let catalog = try session.openCatalog(identity: recent.id)
    let deadline = ContinuousClock.now + .seconds(10)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try catalog.deleteItem(path: "Note.md")
    do {
      _ = try await Recent.reconnect(root, among: known, reopening: old.id, directory: root)
      XCTFail("An undo entry must never be hidden automatically")
    } catch VaultError.Conflict {}
    let copies = try await Recent.backups(identity: recent.id)
    let copy = try XCTUnwrap(copies.first)
    XCTAssertFalse(copy.inRecovery)
    XCTAssertEqual(try Data(contentsOf: copy.exportURL), Data("Original".utf8))
    XCTAssertEqual(try catalog.undoDelete(), "Note.md")
  }
}

extension AutosaveTests {
  func testLostVaultExportKeepsOriginalBytesAndIsolatesIdentities() throws {
    let lost = try Recent.identify(root, among: [])
    let other = try Recent.identify(root, among: [])
    let defaults = UserDefaults.standard
    let key = "lastFile:" + lost.id
    defaults.set("Note.md", forKey: key)
    defer { defaults.removeObject(forKey: key) }
    let legacy = Autosave.journalURL(identity: lost.id, path: "Note.md", directory: root)
    let original = "A\nété\r\n"
    let bytes = try JSONEncoder().encode(Autosave.Draft(expected: "Original", value: original))
    try bytes.write(to: legacy)
    let task = Autosave.journalURL(identity: lost.id, path: "Gone.todotxt\0task", directory: root)
    try TaskDraft.store(TaskDraft(value: "Private"), at: task, identity: lost.id, path: "Gone.todotxt")
    let drafts = try lost.drafts(directory: root)
    XCTAssertEqual(drafts.count, 2)
    XCTAssertEqual(drafts.first { $0.path == "Gone.todotxt" }?.value, "Private")
    let note = try XCTUnwrap(drafts.first { $0.path == "Note.md" })
    XCTAssertEqual(Data(note.value.utf8), Data(original.utf8))
    XCTAssertTrue(try other.drafts(directory: root).isEmpty)
    XCTAssertEqual(try Data(contentsOf: legacy), bytes)
    XCTAssertEqual(try TaskDraft.read(at: task, source: "")?.value, "Private")
  }
}

extension AutosaveTests {
  @MainActor func testCheckboxOnlyChangesTheRenderedDocument() async throws {
    let source = "🪸\r\n- [ ] Plan\r\n"
    try Data(source.utf8).write(to: file)
    let vault = Vault(core: session, folder: Folder(root: root))
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "Note.md" })
    vault.source = source
    let offset = UInt32((source as NSString).range(of: "[").location)
    let box = Checkbox(sourceStart: offset, sourceEnd: offset + 3, offset: offset, checked: false)
    let rendered = NoteRequest(path: "Note.md", source: source, index: nil, generation: 0)
    let other = NoteRequest(path: "Other.md", source: source, index: nil, generation: 0)
    vault.tickCheckbox(box, rendered: other) { XCTFail() }
    XCTAssertFalse(vault.busy)
    var saved = false
    vault.tickCheckbox(box, rendered: rendered) { saved = true }
    while vault.busy { await Task.yield() }
    XCTAssertTrue(saved)
    XCTAssertEqual(try Data(contentsOf: file), Data("🪸\r\n- [x] Plan\r\n".utf8))
    vault.tickCheckbox(box, rendered: rendered) { XCTFail() }
    XCTAssertFalse(vault.busy)
    let newer = "- [ ] Changed on Mac\n"
    try Data(newer.utf8).write(to: file)
    let checked = NoteRequest(path: "Note.md", source: vault.source, index: nil, generation: 0)
    vault.tickCheckbox(box, rendered: checked) { XCTFail() }
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try Data(contentsOf: file), Data(newer.utf8))
    XCTAssertEqual(vault.source, newer)
  }
}

extension AutosaveTests {
  func testCalloutAndNestedListPresentationKeepSourcePositions() throws {
    let source = "> [!NOTE] A quote\n> with **emphasis**\n\n- [ ] one\n    - nested\n"
    let catalog = try session.openCatalog(identity: root.path)
    let rows = NoteRow.rows(catalog.reader(current: "Note.md", source: source).blocks)
    XCTAssertEqual(rows.filter { $0.label.contains("[!NOTE]") }.count, 0)
    XCTAssertEqual(rows.filter { $0.label.contains("A quote") }.count, 1)
    XCTAssertEqual(rows.last?.indent, 1)
    XCTAssertEqual(rows.compactMap(\.checkbox).first?.offset, UInt32((source as NSString).range(of: "[ ]").location))
    XCTAssertEqual(Set(rows.map(\.id)).count, rows.count)
  }
}

extension AutosaveTests {
  func testRemoteImageRequestsAreAnonymousAndRejectDowngrades() throws {
    let https = try XCTUnwrap(URL(string: "https://example.invalid/logo.png"))
    let request = try XCTUnwrap(RemoteImage.request(https))
    XCTAssertFalse(request.httpShouldHandleCookies)
    for header in ["Cookie", "Referer", "Authorization"] {
      XCTAssertNil(request.value(forHTTPHeaderField: header))
    }
    for value in ["http://example.invalid/image", "https://user@example.invalid", "file:///image"] {
      XCTAssertNil(RemoteImage.request(try XCTUnwrap(URL(string: value))))
    }
    XCTAssertTrue(RemoteImage.canDecode(width: 4096, height: 4096))
    XCTAssertFalse(RemoteImage.canDecode(width: 8192, height: 8192))
    XCTAssertFalse(RemoteImage.canDecode(width: Int.max, height: 1))
    XCTAssertFalse(RemoteImage.canDecode(width: 0, height: 2))
  }
}

extension AutosaveTests {
  @MainActor func testTaskSubtreeDeleteUndoAndConcurrentEdit() async throws {
    let list = root.appending(component: "List.todotxt")
    let source = "(B) Parent\r\n    First\r\n        Nested\r\nPeer\r\n"
    try Data(source.utf8).write(to: list)
    let vault = Vault(core: session, folder: Folder(root: root))
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "List.todotxt" })
    vault.source = source
    let row = "(B) Parent"
    vault.taskDraft = TaskDraft(line: 0, original: row, value: row)
    func removeParent() async throws -> TaskDeletion {
      vault.changeTask(.delete, line: 0, original: row, input: row) {}
      while vault.busy { await Task.yield() }
      XCTAssertEqual(try Data(contentsOf: list), Data("Peer\r\n".utf8))
      return try XCTUnwrap(vault.taskDeletion)
    }
    let removed = try await removeParent()
    vault.undoTask(removed)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try Data(contentsOf: list), Data(source.utf8))
    XCTAssertNil(vault.taskDeletion)
    let second = try await removeParent()
    try Data("Mac\n".utf8).write(to: list)
    vault.undoTask(second)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try Data(contentsOf: list), Data("Mac\n".utf8))
    XCTAssertEqual(vault.source, "Mac\n")
    vault.undoTask(second)
    XCTAssertFalse(vault.busy)
    XCTAssertEqual(vault.error, text(key: .taskEditFailed))
  }

  @MainActor func testTaskChildAndPickersPreserveTagsAndRefuseAnObsoleteParent() async throws {
    let list = root.appending(component: "List.todotxt")
    let row = "Plan +project @desk"
    let source = row + "\nElsewhere\n"
    try Data(source.utf8).write(to: list)
    let vault = Vault(core: session, folder: Folder(root: root))
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "List.todotxt" })
    vault.source = source
    let priority = try XCTUnwrap(setTaskPriority(source: row, line: 0, priority: "B"))
    let input = try XCTUnwrap(setTaskDate(source: priority, line: 0, date: "2026-03-07"))
    vault.taskDraft = TaskDraft(line: 0, original: row, value: input)
    vault.changeTask(.child, line: 0, original: row, input: input) {}
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try Data(contentsOf: list), Data(vault.source.utf8))
    XCTAssertTrue(vault.source.hasPrefix("(B) 2026-03-07 Plan +project @desk\n"))
    let tasks = tasksCollapsed(source: vault.source, filter: .all, priority: "", sort: .fileOrder,
                               reverse: false, query: "", collapsed: [0])
    XCTAssertEqual(tasks.rows.map(\.description), ["Plan", "Elsewhere"])
    XCTAssertTrue(try XCTUnwrap(tasks.rows.first).hasChildren)
    vault.changeTask(.update, line: 0, original: row, input: "Wrong") { XCTFail() }
    XCTAssertFalse(vault.busy)
    XCTAssertEqual(vault.taskText, input)
    XCTAssertEqual(vault.error, text(key: .taskEditFailed))
  }
}

extension AutosaveTests {
  @MainActor func testColoringPreservesTextAndFont() {
    let source = "---\r\nname: É🌙\r\n# comment\r\n---\r\nbody: unchanged"
    let font = UIFont.preferredFont(forTextStyle: .body)
    let storage = NSTextStorage(string: source, attributes: [.font: font])
    func fonts() -> [UIFont?] {
      (0..<storage.length).map { storage.attribute(.font, at: $0, effectiveRange: nil) as? UIFont }
    }
    let before = fonts()
    SourceEditor.Coordinator.colorYAML(storage, frontMatter: true, key: .link, muted: .secondaryLabel)
    XCTAssertEqual(Data(storage.string.utf8), Data(source.utf8))
    let string = source as NSString
    XCTAssertEqual(storage.attribute(.foregroundColor, at: string.range(of: "name").location,
      effectiveRange: nil) as? UIColor, .link)
    XCTAssertNil(storage.attribute(.foregroundColor, at: string.range(of: "body").location,
      effectiveRange: nil))
    XCTAssertEqual(fonts(), before)
  }

  @MainActor func testImageOpensWithoutReadingText() async throws {
    let size = CGSize(width: 8, height: 12)
    let png = UIGraphicsImageRenderer(size: size).pngData { context in
      context.fill(CGRect(origin: .zero, size: size))
    }
    try png.write(to: root.appending(component: "Cover.png"))
    let entry = try XCTUnwrap(try session.entries().first { $0.path == "Cover.png" })
    XCTAssertTrue(entry.canOpen)
    XCTAssertEqual(try Vault.read(entry, core: session), "")
    let catalog = try session.openCatalog(identity: root.path)
    let image = await NoteImage.load(.local(path: entry.path), catalog: catalog)
    XCTAssertEqual(try XCTUnwrap(image).size.width / image!.size.height, 2 / 3, accuracy: 0.001)
  }

  @MainActor func testNarrowKeyboardShowsEveryAction() throws {
    let editor = SourceEditor(document: try writer(), note: true)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    coordinator.update(view)
    let row = try XCTUnwrap(coordinator.toolbar.items?.compactMap(\.customView).first as? UIStackView)
    row.frame = CGRect(x: 0, y: 0, width: 224, height: 44)
    row.layoutIfNeeded()
    XCTAssertEqual(row.arrangedSubviews.count, 8)
    for button in row.arrangedSubviews {
      XCTAssertTrue(row.bounds.contains(button.frame))
      XCTAssertGreaterThanOrEqual(button.bounds.width, Tokens.iconMd)
    }
  }
}

extension AutosaveTests {
  @MainActor private func taskSheet(_ source: String, identity: String = UUID().uuidString) throws -> Vault {
    let path = "List.todotxt"
    try Data(source.utf8).write(to: root.appending(component: path))
    let vault = Vault(core: session, identity: identity, folder: Folder(root: root))
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == path })
    vault.source = source
    let row = try XCTUnwrap(source.components(separatedBy: "\n").first)
      .trimmingCharacters(in: .whitespacesAndNewlines)
    vault.beginTask(TaskDraft(line: 0, original: row, value: row))
    XCTAssertTrue(vault.taskEditing)
    return vault
  }

  @MainActor func testTaskTypingBackgroundAndClosePreserveMetadata() async throws {
    let original = "\tx 2026-12-24 (B) 2026-12-23 Plan +project @desk  id:007  \r\nLast"
    let vault = try taskSheet(original)
    XCTAssertEqual(vault.taskText, "Plan +project @desk")
    vault.taskText = "Call +new @home"
    vault.flushBackground()
    let writer = try XCTUnwrap(vault.autosave)
    let saved = await writer.flush()
    XCTAssertTrue(saved)
    XCTAssertEqual(try session.readText(path: "List.todotxt"),
                   original.replacingOccurrences(of: "Plan +project @desk", with: "Call +new @home"))
    vault.taskText = ""
    let template = try XCTUnwrap(vault.taskDraft?.template)
    vault.editDescription("", in: try XCTUnwrap(setTaskPriority(source: template, line: 0, priority: "C")))
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertNil(vault.autosave)
    XCTAssertFalse(vault.taskEditing)
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "\tx 2026-12-24 (C) 2026-12-23 Plan +project @desk  id:007  \r\nLast")
  }

  @MainActor func testTaskRestartFromLastKeystrokeBeforeWriterRuns() async throws {
    let id = UUID().uuidString
    let source = "(B) 2026-12-23 Plan\n  Child\n"
    let vault = try taskSheet(source, identity: id)
    let entry = try XCTUnwrap(vault.current)
    let journal = Autosave.journalURL(identity: id, path: entry.path, directory: .applicationSupportDirectory)
    vault.taskText = ""
    vault.taskText = "Last 🌙 +trip"
    // Capture exactly what a process stop leaves on disk before yielding to the writer.
    let pending = try Data(contentsOf: journal)
    let disk = try Data(contentsOf: root.appending(component: entry.path))
    XCTAssertEqual(disk, Data(source.utf8))
    vault.closeTask()
    while vault.busy { await Task.yield() }
    try disk.write(to: root.appending(component: entry.path))
    try pending.write(to: journal)
    let reopened = Vault(core: session, identity: id, folder: Folder(root: root))
    reopened.select(entry)
    let deadline = ContinuousClock.now + .seconds(5)
    while (reopened.current == nil || reopened.busy) && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(try session.readText(path: entry.path), "(B) 2026-12-23 Last 🌙 +trip\n  Child\n")
    XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
    XCTAssertFalse(reopened.conflict)
  }

  @MainActor func testTaskConcurrentChangeKeepsBothVersions() async throws {
    let vault = try taskSheet("Plan\n")
    try Data("Desktop\n".utf8).write(to: root.appending(component: "List.todotxt"))
    vault.taskText = "Phone"
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertTrue(vault.conflict)
    XCTAssertEqual(vault.autosave?.value, "Phone\n")
    vault.resolveConflict(keep: false)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "Desktop\n")
    let copy = try XCTUnwrap(try session.entries().first { $0.icon == "todo" && $0.path != "List.todotxt" })
    XCTAssertEqual(try session.readText(path: copy.path), "Phone\n")
  }

  @MainActor func testTaskDeleteDuringTypingUndoesToLatestEdit() async throws {
    let vault = try taskSheet("Plan\n  Child\nPeer\n")
    vault.taskText = "Updated"
    vault.changeTask(.delete, line: 0, original: "Plan", input: vault.taskText) {}
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "Peer\n")
    vault.undoTask(try XCTUnwrap(vault.taskDeletion))
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "Updated\n  Child\nPeer\n")
  }

  func testTaskMenuAndInitialCreationOrder() {
    let options = TaskOptions()
    XCTAssertFalse(TaskOptions.sorts.contains(.fileOrder))
    XCTAssertEqual(options.sort, .date)
    let list = tasks(source: "No date\n2026-12-01 Late\n2026-01-01 First\n  2026-12-30 Child",
                     filter: options.filter, priority: "", sort: options.sort, reverse: options.reverse, query: "")
    XCTAssertEqual(list.rows.map(\.line), [2, 3, 1, 0])
  }
}

extension AutosaveTests {
  @MainActor func testBlankTaskKeepsOpeningTextOnDiskAndInRestartJournal() async throws {
    let identity = UUID().uuidString
    let original = "Plan\n  Child\nPeer\n"
    let vault = try taskSheet(original, identity: identity)
    let writer = try XCTUnwrap(vault.autosave)
    vault.taskText = "Temporary"
    _ = await writer.flush()
    vault.taskText = "   "
    let journal = Autosave.journalURL(
      identity: identity, path: "List.todotxt", directory: .applicationSupportDirectory)
    let pending = try JSONDecoder().decode(Autosave.Draft.self, from: Data(contentsOf: journal))
    XCTAssertEqual(pending.value, original)
    XCTAssertEqual(vault.taskText, "   ")
    _ = await writer.flush()
    XCTAssertEqual(try session.readText(path: "List.todotxt"), original)
    let dated = try XCTUnwrap(setTaskDate(source: original, line: 0, date: "2026-12-23"))
    vault.editDescription("", in: dated)
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), dated)
    let completed = try taskSheet("x Plan\n")
    completed.taskText = ""
    completed.closeTask()
    while completed.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "x Plan\n")
  }
}

extension AutosaveTests {
  @MainActor func testTaskSheetReportsConflictBeforeClosingAndKeepsTyping() async throws {
    let vault = try taskSheet("Plan\n")
    try Data("Desktop\n".utf8).write(to: root.appending(component: "List.todotxt"))
    vault.taskText = "Phone"
    let writer = try XCTUnwrap(vault.autosave)
    _ = await writer.flush()
    XCTAssertEqual(vault.error, text(key: .conflict))
    XCTAssertTrue(vault.taskEditing)
    vault.error = nil
    vault.taskText = "Phone latest"
    XCTAssertEqual(writer.value, "Phone latest\n")
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertTrue(vault.conflict)
    vault.resolveConflict(keep: true)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.source, "Phone latest\n")
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "Desktop\n")
  }

  @MainActor func testTaskSheetClearsFailureAfterSuccessfulRetry() async throws {
    let vault = try taskSheet("Plan\n")
    let writer = try XCTUnwrap(vault.autosave)
    let offline = Folder(root: root, available: { _ in throw VaultError.Unavailable })
    writer.folder = offline
    vault.taskText = "Phone"
    _ = await writer.flush()
    let deadline = ContinuousClock.now + .seconds(3)
    while !vault.conflict && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertTrue(vault.conflict)
    XCTAssertEqual(vault.error, text(key: .taskEditFailed))
    vault.error = nil
    writer.folder = nil
    vault.taskText = "Latest"
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertFalse(vault.conflict)
    XCTAssertNil(vault.error)
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "Latest\n")
    withExtendedLifetime(offline) {}
  }
}

extension AutosaveTests {
  @MainActor func testTaskReturnAndPastedLineBreaksBecomeSpaces() async throws {
    let vault = try taskSheet("Plan\n  Child\n")
    vault.taskText = "Plan\n"
    XCTAssertEqual(vault.taskText, "Plan ")
    vault.taskText = "Plan\r\nnext\rthen\u{2028}finish"
    XCTAssertEqual(vault.taskText, "Plan next then finish")
    XCTAssertNil(vault.error)
    vault.closeTask()
    while vault.busy { await Task.yield() }
    XCTAssertEqual(try session.readText(path: "List.todotxt"), "Plan next then finish\n  Child\n")
  }
}

extension AutosaveTests {
  @MainActor func testFormatDuringComposition() async throws {
    let save = try writer()
    let editor = SourceEditor(document: save, note: true)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    let window = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first)
    window.addSubview(view)
    defer { view.removeFromSuperview() }
    view.frame = window.bounds
    view.selectedRange = NSRange(location: 8, length: 0)
    view.setMarkedText("に", selectedRange: NSRange(location: 1, length: 0))
    XCTAssertNotNil(view.markedTextRange)
    coordinator.performPanel(.style(.h2), in: view)
    XCTAssertNil(view.markedTextRange)
    XCTAssertEqual(view.text, "## Originalに")
    let saved = await save.flush()
    XCTAssertTrue(saved)
    XCTAssertEqual(try Data(contentsOf: file), Data("## Originalに".utf8))
    coordinator.perform(.undo, in: view)
    XCTAssertEqual(view.text, "Originalに")
    view.selectedRange = NSRange(location: 9, length: 0)
    view.insertText("ほ")
    XCTAssertEqual(view.text, "Originalにほ")
    let continued = await save.flush()
    XCTAssertTrue(continued)
    XCTAssertEqual(try Data(contentsOf: file), Data("Originalにほ".utf8))
  }
}

extension AutosaveTests {
  @MainActor func testTitleAndDoneDiscardOnlyPredictions() async throws {
    let save = try writer()
    let vault = Vault(core: session, folder: Folder(root: root))
    vault.current = try XCTUnwrap(try session.entries().first { $0.path == "Note.md" })
    vault.autosave = save
    vault.newTitle = "Note"
    let editor = SourceEditor(document: save, note: true, vault: vault)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    view.selectedRange = NSRange(location: 4, length: 0)
    view.setMarkedText("book", selectedRange: NSRange(location: 0, length: 0))
    XCTAssertEqual(view.text, "Notebook")
    vault.submitTitle()
    XCTAssertNil(vault.newTitle)
    XCTAssertEqual(view.text, "Note")
    coordinator.showBody(view)
    view.selectedRange = NSRange(location: 8, length: 0)
    view.insertText(" journ")
    view.setMarkedText("ée", selectedRange: NSRange(location: 0, length: 0))
    XCTAssertEqual(view.text, "Original journée")
    vault.finishEditing()
    while vault.busy { await Task.yield() }
    XCTAssertNil(vault.autosave)
    XCTAssertEqual(view.text, "Original journ")
    XCTAssertEqual(try Data(contentsOf: file), Data("Original journ".utf8))
  }
}
