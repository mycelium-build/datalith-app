import XCTest

@testable import Datalith

final class BaseTests: XCTestCase {
  func testDocumentationTableAndUnknownView() async throws {
    let source = try XCTUnwrap(documentationFile(name: "Overview.base"))
    let catalog = try documentationCatalog()
    let graph = catalog.baseView(source: source, selectedName: nil)
    try await waitForResult(graph)
    XCTAssertEqual(graph.state(), .unknownView)
    XCTAssertNotNil(graph.issue())
    XCTAssertEqual(graph.views().last?.name, "Notes")
    let table = catalog.baseView(source: source, selectedName: "Notes")
    try await waitForResult(table)
    let info = try XCTUnwrap(table.info())
    XCTAssertGreaterThan(info.count, 0)
    let pages = BasePages(table, info: info)
    XCTAssertNil(pages.row(info.count))
    let first = try XCTUnwrap(pages.row(0))
    XCTAssertFalse(first.cells.contains(where: \.editable))
    XCTAssertEqual(first.cells.first?.links.first?.destination, .local(path: first.path))
    XCTAssertEqual(pages.row(info.count - 1)?.index, info.count - 1)
  }

  private func waitForResult(_ request: BaseRequest) async throws {
    let limit = ContinuousClock.now + .seconds(30)
    while request.state() == .loading && ContinuousClock.now < limit {
      try await Task.sleep(for: .milliseconds(20))
    }
    XCTAssertNotEqual(request.state(), .loading)
  }
}

extension BaseTests {
  func testCellConflictPreservesTypedValueAndExternalText() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let source = "---\nrating: 4\n---\nOriginal"
    let note = root.appending(component: "Example.md")
    try Data(source.utf8).write(to: note)
    let session = MobileVault(provider: Folder(root: root), readOnly: false)
    let index = try session.openCatalog(identity: root.path)
    let request = index.baseView(
      source: "views: [{type: table, name: Notes, order: [file.name, rating]}]", selectedName: nil)
    try await waitForResult(request)
    let record = try XCTUnwrap(request.rows(offset: 0, count: 1).first)
    let journal = root.appending(component: ".cell")
    let draft = try CellDraft(
      request: request, record: record, column: 1, expected: source, journal: journal)
    try draft.edit("4x")
    XCTAssertNotNil(draft.validation)
    let copy = try JSONDecoder().decode(CellBackup.self, from: Data(contentsOf: journal))
    XCTAssertEqual(copy.text, "4x")
    try draft.edit("5")
    XCTAssertNil(draft.validation)
    let edit = try draft.prepared()
    try edit.save()
    XCTAssertEqual(try session.readText(path: record.path), edit.source())
    try edit.undo()
    XCTAssertEqual(try Data(contentsOf: note), Data(source.utf8))
    let external = source + " outside"
    try session.save(path: record.path, expected: source, data: external)
    XCTAssertThrowsError(try edit.save()) { XCTAssertEqual($0 as? VaultError, .Conflict) }
    let path = try draft.backup.saveCopy(in: session)
    XCTAssertNotEqual(path, record.path)
    XCTAssertEqual(try session.readText(path: path), edit.source())
    XCTAssertEqual(try session.readText(path: record.path), external)
  }
}
