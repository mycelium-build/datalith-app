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
}
