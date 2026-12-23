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
