import XCTest

@testable import Datalith

final class VaultTests: XCTestCase {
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
