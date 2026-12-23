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

  func testCatalogTimings() async throws {
    for number in 1..<2000 {
      let value =
        "Orchid № \(number)\n\n" + String(repeating: "A paragraph of ordinary text. ", count: 16)
      try Data(value.utf8).write(to: root.appending(component: "\(number).md"))
    }
    let start = ContinuousClock.now
    let index = try session.openCatalog(identity: root.path)
    func ready() async throws {
      let deadline = ContinuousClock.now + .seconds(90)
      while index.state() == .loading && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(10))
      }
      XCTAssertEqual(index.state(), .ready)
    }
    try await ready()
    let opened = ContinuousClock.now
    try index.refresh()
    try await ready()
    let refreshed = ContinuousClock.now
    let hits = try index.search(query: "Orchid")
    let searched = ContinuousClock.now
    XCTAssertFalse(hits.isEmpty)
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
