import XCTest

@testable import Datalith

final class VaultTests: XCTestCase {
  func testUnsafeVolumeRefusesDeletionAndFailedUndoRemainsExportable() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let folder = Folder(root: root, exclusiveRenaming: { _ in false })
    try folder.create(path: "Note.md", folder: false, data: Data("original".utf8))
    let unsafe = MobileVault(provider: folder, readOnly: false)
    let protected = try unsafe.openCatalog(identity: root.path)
    try await ready(protected)
    XCTAssertThrowsError(try protected.deleteItem(path: "Note.md")) {
      XCTAssertEqual($0 as? VaultError, .CannotRestore)
    }
    XCTAssertEqual(try unsafe.readText(path: "Note.md"), "original")
    let ordinary = MobileVault(provider: Folder(root: root), readOnly: false)
    let catalog = try ordinary.openCatalog(identity: UUID().uuidString)
    try await ready(catalog)
    try catalog.deleteItem(path: "Note.md")
    try folder.create(path: "Note.md", folder: false, data: Data("other".utf8))
    XCTAssertThrowsError(try catalog.undoDelete())
    let copy = try XCTUnwrap(try catalog.recoveryCopies().first)
    XCTAssertEqual(copy.originalPath, "Note.md")
    XCTAssertEqual(try Data(contentsOf: copy.exportURL), Data("original".utf8))
    XCTAssertEqual(try ordinary.readText(path: "Note.md"), "other")
  }

  private func ready(_ catalog: MobileCatalog) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while catalog.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(catalog.state(), .ready)
  }

  func testPlaceholderSkippedUntilRefresh() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let marker = root.appending(component: ".downloaded")
    let folder = Folder(root: root, available: { url in
      url.lastPathComponent != "Cloud.md" || FileManager.default.fileExists(atPath: marker.path)
    })
    let session = MobileVault(provider: folder, readOnly: false)
    try folder.create(path: "Cloud.md", folder: false, data: Data("Marzipan".utf8))
    try folder.create(path: "Local.md", folder: false, data: Data("Tea".utf8))
    XCTAssertEqual(try session.entries().count, 2)
    let catalog = try session.openCatalog(identity: root.path)
    try await ready(catalog)
    XCTAssertThrowsError(try folder.read(path: "Cloud.md"))
    XCTAssertEqual(catalog.skippedFiles(), ["Cloud.md"])
    XCTAssertTrue(try catalog.search(query: "Marzipan").isEmpty)
    try session.save(path: "Local.md", expected: "Tea", data: "Coffee")
    try Data().write(to: marker)
    try catalog.refresh()
    try await ready(catalog)
    XCTAssertTrue(catalog.skippedFiles().isEmpty)
    XCTAssertEqual(try catalog.search(query: "Marzipan").first?.item.path, "Cloud.md")
  }

  @MainActor func testBackgroundTaskCoversOperationWithNoEditor() {
    let vault = Vault()
    vault.busy = true
    vault.flushBackground()
    XCTAssertNotEqual(vault.backgroundTask, .invalid)
    let id = vault.backgroundTask
    vault.flushBackground()
    XCTAssertEqual(vault.backgroundTask, id)
    vault.busy = false
    XCTAssertEqual(vault.backgroundTask, .invalid)
  }

  func testPersistentUndoOnReopen() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let folder = Folder(root: root)
    try folder.create(path: "Note.md", folder: false, data: Data("original".utf8))
    try folder.create(path: "Other.md", folder: false, data: Data("other".utf8))
    do {
      let session = MobileVault(provider: folder, readOnly: false)
      let catalog = try session.openCatalog(identity: root.path)
      try await ready(catalog)
      try catalog.deleteItem(path: "Note.md")
    }
    let session = MobileVault(provider: folder, readOnly: false)
    let reopened = try session.openCatalog(identity: root.path)
    try await ready(reopened)
    XCTAssertEqual(try reopened.undoPaths().first, "Note.md")
    XCTAssertEqual(try reopened.undoDelete(), "Note.md")
    XCTAssertEqual(try session.readText(path: "Note.md"), "original")
    XCTAssertTrue(try reopened.undoPaths().isEmpty)
  }

  private final class LocalVersion: ConflictVersion {
    let url: URL
    var isResolved = false
    init(_ url: URL) { self.url = url }
  }

  func testUnresolvedVersionsBecomeVisibleCopies() throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let folder = Folder(root: root)
    let session = MobileVault(provider: folder, readOnly: false)
    try folder.create(path: "Note.md", folder: false, data: Data("current".utf8))
    let versions = try ["first", "second"].map { value in
      let file = root.appending(component: "." + value)
      try Data(value.utf8).write(to: file)
      return LocalVersion(file)
    }
    let missing = LocalVersion(root.appending(component: ".gone"))
    let result = folder.preserveVersions(in: session, paths: ["Note.md"]) { _ in
      [missing] + versions
    }
    XCTAssertEqual(result.copies.count, 2)
    XCTAssertEqual(result.failed, ["Note.md"])
    let files = try session.entries().filter(\.readable)
    XCTAssertEqual(files.count, 3)
    XCTAssertEqual(try session.readText(path: "Note.md"), "current")
    XCTAssertEqual(try Set(files.map { try session.readText(path: $0.path) }), ["current", "first", "second"])
    XCTAssertTrue(versions.allSatisfy(\.isResolved))
    XCTAssertFalse(missing.isResolved)
  }

  func testAccentedOperations() async throws {
    for name in ["Été", "E\u{301}te\u{301}"] {
      let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
      defer { try? FileManager.default.removeItem(at: root) }
      let folder = Folder(root: root)
      let session = MobileVault(provider: folder, readOnly: false)
      let original = name + ".md"
      let destination = name + " Réunion.md"
      try folder.create(path: original, folder: false, data: Data("Notes".utf8))
      try folder.create(path: "Links.md", folder: false, data: Data("[[\(name)]]".utf8))
      try folder.create(path: name, folder: true, data: Data())
      func listed(_ path: String) throws -> Bool {
        try folder.list().contains { $0.path.utf8.elementsEqual(path.utf8) }
      }
      XCTAssertTrue(try listed(original))
      XCTAssertTrue(try listed(name))
      let catalog = try session.openCatalog(identity: root.path)
      let deadline = ContinuousClock.now + .seconds(10)
      while catalog.state() == .loading && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(10))
      }
      let (created, _) = try FileOperation.create(.newNote, "", "Untitled").apply(
        to: session, catalog: catalog)
      let untitled = try XCTUnwrap(try session.entries().first { $0.path == created })
      let title = "Réunion " + name
      let (titled, _) = try FileOperation.rename(untitled, title + ".md").apply(
        to: session, catalog: catalog)
      XCTAssertTrue(try listed(title + ".md"))
      try session.save(path: try XCTUnwrap(titled), expected: "", data: "Body")
      XCTAssertTrue(try listed(title + ".md"))
      let entry = try XCTUnwrap(try session.entries().first { $0.path == original })
      let (renamed, _) = try FileOperation.rename(entry, destination).apply(
        to: session, catalog: catalog)
      XCTAssertEqual(renamed, destination)
      XCTAssertTrue(try listed(destination))
      XCTAssertTrue(try session.readText(path: "Links.md").contains("Réunion"))
      let moved = try catalog.moveItem(path: destination, parent: name).path
      XCTAssertTrue(try listed(name + "/" + destination))
      let copy = try catalog.duplicate(path: moved)
      XCTAssertTrue(try listed(copy))
      try catalog.deleteItem(path: moved)
      XCTAssertEqual(try catalog.undoDelete(), moved)
      XCTAssertTrue(try listed(moved))
      XCTAssertEqual(try session.readText(path: moved), "Notes")
    }
  }

  func testMissingLeafUnderPrivateVar() throws {
    let root = URL(fileURLWithPath: "/private/var/tmp").appending(component: UUID().uuidString)
    let manager = FileManager.default
    try manager.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: root) }
    let folder = Folder(root: root)
    let data = Data("Café".utf8)
    try folder.create(path: "A", folder: true, data: Data())
    try folder.create(path: "A/new.md", folder: false, data: data)
    try folder.rename(from: "A/new.md", to: "other.md")
    XCTAssertEqual(try folder.read(path: "other.md"), data)
    try manager.createSymbolicLink(at: root.appending(component: "alias"), withDestinationURL: root)
    XCTAssertThrowsError(try folder.read(path: "alias/other.md"))
    XCTAssertThrowsError(try folder.read(path: "../other.md"))
  }

  func testExclusiveCreateNeverReplacesExistingBytes() throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    let manager = FileManager.default
    try manager.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: root) }
    let folder = Folder(root: root)
    let original = Data(repeating: 42, count: 100_000)
    try folder.create(path: "A.md", folder: false, data: original)
    XCTAssertThrowsError(try folder.create(path: "A.md", folder: false, data: Data("new".utf8)))
    XCTAssertEqual(try folder.read(path: "A.md"), original)
    XCTAssertEqual(try manager.contentsOfDirectory(atPath: root.path), ["A.md"])
  }

  func testHiddenChildrenAndLinksPreventPartialDeletion() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    let manager = FileManager.default
    let hidden = root.appending(path: "W/.hidden")
    try manager.createDirectory(at: hidden, withIntermediateDirectories: true)
    defer { try? manager.removeItem(at: root) }
    let dotFile = root.appending(path: "W/.private")
    try Data("private".utf8).write(to: dotFile)
    try Data("secret".utf8).write(to: hidden.appending(component: "secret.md"))
    try manager.createSymbolicLink(at: root.appending(path: "W/link"), withDestinationURL: root)
    let folder = Folder(root: root)
    let source = Data("visible".utf8)
    try folder.create(path: "W/A.md", folder: false, data: source)
    let paths = try folder.list().map(\.path)
    XCTAssertTrue(paths.contains("W/.private"))
    XCTAssertTrue(paths.contains("W/.hidden"))
    XCTAssertTrue(paths.contains("W/.unlisted"))
    XCTAssertFalse(paths.contains("W/.hidden/secret.md"))
    let session = MobileVault(provider: folder, readOnly: false)
    XCTAssertEqual(try session.entries().map(\.path), ["W", "W/A.md"])
    let index = try session.openCatalog(identity: root.path)
    let deadline = ContinuousClock.now + .seconds(10)
    while index.state() == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertEqual(index.state(), .ready)
    XCTAssertThrowsError(try index.deleteItem(path: "W")) {
      XCTAssertEqual($0 as? VaultError, .UnlistedChildren)
    }
    XCTAssertEqual(try folder.read(path: "W/A.md"), source)
    XCTAssertEqual(try Data(contentsOf: dotFile), Data("private".utf8))
    XCTAssertEqual(
      try Data(contentsOf: hidden.appending(component: "secret.md")), Data("secret".utf8))
    XCTAssertEqual(
      try manager.destinationOfSymbolicLink(atPath: root.appending(path: "W/link").path), root.path)
  }
}

extension VaultTests {
  @MainActor func testDrawerRelease() {
    for travel in [8, 20, 60, 100] {
      XCTAssertTrue(SlidingDrawer.opens(position: CGFloat(travel), velocity: 200, width: 344))
    }
    XCTAssertFalse(SlidingDrawer.opens(position: 210, velocity: -80, width: 344))
    XCTAssertFalse(SlidingDrawer.opens(position: 172, velocity: 60, width: 344))
    XCTAssertTrue(SlidingDrawer.opens(position: 180, velocity: -60, width: 344))
  }

  @MainActor func testDrawerFlushAndConflict() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let folder = Folder(root: root)
    try folder.create(path: "Note.md", folder: false, data: Data())
    let session = MobileVault(provider: folder, readOnly: false)
    let writer = try Autosave(session: session, identity: root.path, path: "Note.md", source: "", directory: root)
    let vault = Vault()
    vault.autosave = writer
    vault.editing = true
    writer.edit("first")
    await withCheckedContinuation { continuation in vault.openDrawer { continuation.resume() } }
    XCTAssertTrue(vault.drawer && vault.editing)
    XCTAssertEqual(try session.readText(path: "Note.md"), "first")
    vault.drawer = false
    try session.save(path: "Note.md", expected: "first", data: "external")
    writer.edit("second")
    await withCheckedContinuation { continuation in vault.openDrawer { continuation.resume() } }
    XCTAssertFalse(vault.drawer)
    XCTAssertTrue(vault.conflict)
    XCTAssertEqual(writer.value, "second")
    XCTAssertEqual(try session.readText(path: "Note.md"), "external")
  }
}

extension VaultTests {
  func testInstalledVersionMatchesDesktopWorkspace() throws {
    let installed = try XCTUnwrap(
      Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)
    XCTAssertEqual(installed, workspaceVersion())
  }
}

extension VaultTests {
  func testJournalWritesAndMigratedCopiesUseFileProtection() throws {
    let directory = URL.temporaryDirectory.appending(component: UUID().uuidString)
    let recovery = directory.appending(path: "mobile-vaults/key/.datalith/recovery")
    try FileManager.default.createDirectory(at: recovery, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    let old = recovery.appending(component: "Note.md")
    try Data("Private text".utf8).write(to: old, options: .completeFileProtectionUntilFirstUserAuthentication)
    let journal = directory.appending(component: "file.draft")
    try PrivateFiles.write(["value": "Private text"], to: journal)
    #if targetEnvironment(simulator)
      // The simulator accepts this request but does not expose protection on disk.
      // Observe just this synchronous migration and forward every call to Foundation.
      let selector = #selector(FileManager.setAttributes(_:ofItemAtPath:))
      let method = try XCTUnwrap(class_getInstanceMethod(FileManager.self, selector))
      typealias ErrorPointer = AutoreleasingUnsafeMutablePointer<NSError?>?
      typealias SetAttributes = @convention(c) (FileManager, Selector, NSDictionary, NSString, ErrorPointer) -> Bool
      let original = method_getImplementation(method)
      let apply = unsafeBitCast(original, to: SetAttributes.self)
      let thread = Thread.current
      var requests: [String: FileProtectionType] = [:]
      let observe: @convention(block) (FileManager, NSDictionary, NSString, ErrorPointer) -> Bool = {
        manager, attributes, path, error in
        let success = apply(manager, selector, attributes, path, error)
        if success, Thread.current === thread, let type = attributes[FileAttributeKey.protectionKey] as? FileProtectionType {
          requests[path as String] = type
        }
        return success
      }
      let observer = imp_implementationWithBlock(observe)
      method_setImplementation(method, observer)
      defer {
        method_setImplementation(method, original)
        imp_removeBlock(observer)
      }
    #else
      let written = try FileManager.default.attributesOfItem(atPath: journal.path)
      XCTAssertEqual(written[.protectionKey] as? FileProtectionType, .completeUnlessOpen)
    #endif
    try PrivateFiles.protect(in: directory)
    for url in [old, journal] {
      #if targetEnvironment(simulator)
        XCTAssertEqual(requests[url.path], .completeUnlessOpen, url.lastPathComponent)
      #else
        let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
        XCTAssertEqual(attributes[.protectionKey] as? FileProtectionType, .completeUnlessOpen)
      #endif
    }
  }
}
