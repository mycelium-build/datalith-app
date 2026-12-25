#if targetEnvironment(simulator)
import XCTest

final class BoardTests: XCTestCase {
  private let app = XCUIApplication()
  private let original = "---\nstatus: Backlog\n---\nPlan the trip.\n"

  private func temporaryVault() throws -> URL {
    continueAfterFailure = false
    let id = UUID().uuidString
    let root = URL.temporaryDirectory.appending(path: id, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    addTeardownBlock { [app] in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    return root
  }

  private func launch(_ root: URL, file: String = "Projects.base") throws {
    let id = root.lastPathComponent
    let recent = [
      "id": id, "name": id, "location": root.path,
      "bookmark": try root.bookmarkData().base64EncodedString(),
    ]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = [
      "-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, file, "-showFiles",
      "NO",
    ]
    app.launch()
  }

  private func openBoard(_ property: String = "status", columns: [String] = ["Backlog", "Done"])
    throws -> URL
  {
    let root = try temporaryVault()
    let board = """
      filters: 'file.ext == "md"'
      views:
        - type: kanban
          name: Board
          columnWidth: 218
          groupBy: {property: \(property)}
          order: [file.name]
      """
    try Data(board.utf8).write(to: root.appending(path: "Projects.base"))
    for (i, column) in columns.enumerated() {
      let folder = root.appending(path: column)
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
      let titles =
        i == 0
        ? [
          "Atlas", "Books", "Dinner", "Garden", "Maps", "Train", "Weekend", "Winter", "Work",
          "Zoo",
        ] : ["Review \(i)"]
      for title in titles {
        let note = original.replacingOccurrences(of: "Backlog", with: column)
        try Data(note.utf8).write(to: folder.appending(path: title + ".md"))
      }
    }
    try launch(root)
    XCTAssertTrue(atlas.waitForExistence(timeout: 20))
    return root.appending(path: "Backlog/Atlas.md")
  }

  func testTableKeepsHeadingsAndNamesWhileScrollingTwoThousandRows() throws {
    let root = try temporaryVault()
    let source = """
      filters: 'file.ext == "md"'
      formulas: {twice: 'rating * 2'}
      properties:
        file.name: {displayName: Book}
        formula.twice: {displayName: Points}
      views:
        - type: table
          name: Library
          order: [file.name, formula.twice, author, publisher, collection, rating, file.size, file.ext]
      """
    try Data(source.utf8).write(to: root.appending(path: "Projects.base"))
    let note = """
      ---
      rating: 7
      author: Ursula K. Le Guin
      publisher: University of California Press
      collection: Contemporary fiction and essays
      ---
      """
    for i in 0..<2000 {
      try Data(note.utf8).write(to: root.appending(path: String(format: "Volume %04d.md", i)))
    }
    try launch(root)
    let heading = app.staticTexts["Book"].firstMatch
    XCTAssertTrue(heading.waitForExistence(timeout: 40))
    let origin = heading.frame.origin
    let points = app.staticTexts["14"].firstMatch
    XCTAssertTrue(points.isHittable)
    points.tap()
    XCTAssertFalse(app.alerts.firstMatch.exists)
    let table = app.scrollViews.containing(.staticText, identifier: "Book").firstMatch
    let books = table.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Volume '"))
    let first = books.firstMatch.label
    table.swipeUp()
    XCTAssertEqual(heading.frame.minY, origin.y, accuracy: 1)
    let book = try XCTUnwrap(books.allElementsBoundByIndex.first {
      $0.frame.midY > heading.frame.maxY && $0.isHittable
    })
    XCTAssertNotEqual(book.label, first)
    let name = book.label
    let x = book.frame.minX
    table.swipeLeft()
    XCTAssertTrue(app.staticTexts["rating"].firstMatch.isHittable)
    XCTAssertEqual(heading.frame.minX, origin.x, accuracy: 1)
    let pinned = table.buttons[name].firstMatch
    XCTAssertEqual(pinned.frame.minX, x, accuracy: 1)
    XCTAssertTrue(pinned.isHittable)
    table.swipeRight()
    XCTAssertTrue(app.staticTexts["Points"].firstMatch.isHittable)
    if app.frame.width < 600 {
      let start = pinned.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: table.frame.width * 0.7, dy: 0)))
      XCTAssertTrue(app.buttons["Settings"].firstMatch.waitForExistence(timeout: 5))
    }
  }

  func testReturnToChosenBoardAndScrolledColumn() throws {
    let root = try temporaryVault()
    let source = """
      filters: 'file.ext == "md"'
      views:
        - {type: table, name: List, order: [file.name]}
        - {type: kanban, name: Trips, groupBy: {property: status}, order: [file.name]}
      """
    try Data(source.utf8).write(to: root.appending(path: "Map.base"))
    for i in 0..<50 {
      let status = i == 0 ? "Done" : "Backlog"
      try Data("---\nstatus: \(status)\n---\nRoute".utf8)
        .write(to: root.appending(path: String(format: "Walk %02d.md", i)))
    }
    try launch(root, file: "Map.base")
    let list = app.buttons["List"].firstMatch
    XCTAssertTrue(list.waitForExistence(timeout: 20))
    list.tap()
    app.buttons["Trips"].firstMatch.tap()
    let board = app.scrollViews["kanban"].firstMatch
    XCTAssertTrue(board.waitForExistence(timeout: 10))
    XCTAssertEqual(app.buttons["fileTitle"].firstMatch.frame.midY,
                   app.buttons["Trips"].firstMatch.frame.midY, accuracy: 3)
    let column = board.scrollViews.firstMatch
    column.swipeUp(velocity: .slow)
    let cards = column.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Walk '"))
    let card = try XCTUnwrap(cards.allElementsBoundByIndex.first {
      $0.frame.midY > column.frame.midY && $0.isHittable
    })
    let label = card.label
    let y = card.frame.minY
    card.tap()
    XCTAssertTrue(app.staticTexts["Route"].firstMatch.waitForExistence(timeout: 5))
    app.buttons["Back"].firstMatch.tap()
    let returned = board.buttons[label].firstMatch
    XCTAssertTrue(returned.waitForExistence(timeout: 10))
    XCTAssertEqual(returned.frame.minY, y, accuracy: 3)
  }

  private var atlas: XCUIElement { app.buttons["Atlas"].firstMatch }

  private func check(_ file: URL, _ value: String) throws {
    let written = NSPredicate { _, _ in (try? Data(contentsOf: file)) == Data(value.utf8) }
    let saved = XCTNSPredicateExpectation(predicate: written, object: nil)
    _ = XCTWaiter.wait(for: [saved], timeout: 8)
    XCTAssertEqual(try Data(contentsOf: file), Data(value.utf8))
  }

  // The horizontal scroll view extends underneath the Duo's side toolbar.
  private var boardEdge: XCUICoordinate {
    app.buttons["Board"].firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 1))
      .withOffset(CGVector(dx: 8, dy: 192))
  }

  func testFolderDropAndUndo() throws {
    let source = try openBoard("file.folder")
    let target = source.deletingLastPathComponent().deletingLastPathComponent().appending(
      path: "Done/Atlas.md")
    let review = app.buttons["Review 1"].firstMatch
    let board = app.scrollViews["kanban"].firstMatch
    let visible = review.exists && board.frame.contains(review.frame) && review.isHittable
    let destination =
      visible
      ? review.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      : boardEdge.withOffset(CGVector(dx: -28, dy: 0))
    atlas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      .press(
        forDuration: 0.6, thenDragTo: destination, withVelocity: .slow, thenHoldForDuration: 2.5)
    try check(target, original)
    XCTAssertFalse(FileManager.default.fileExists(atPath: source.path))
    app.buttons["Undo"].firstMatch.tap()
    try check(source, original)
    XCTAssertFalse(FileManager.default.fileExists(atPath: target.path))
  }

  func testCancelAndOpen() throws {
    let file = try openBoard()
    let start = atlas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    for destination in [
      app.buttons["Dinner"].firstMatch, app.buttons["fileTitle"].firstMatch,
    ] {
      start.press(
        forDuration: 0.6,
        thenDragTo: destination.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)))
      XCTAssertFalse(app.buttons["Undo"].firstMatch.exists)
      XCTAssertEqual(try Data(contentsOf: file), Data(original.utf8))
    }
    atlas.tap()
    XCTAssertTrue(app.staticTexts["Plan the trip."].firstMatch.waitForExistence(timeout: 5))
  }

  func testReadOnlyGroupExplainsRefusal() throws {
    let source = try openBoard("file.name")
    atlas.press(forDuration: 0.8)
    let message = app.alerts.staticTexts["File properties are read-only"].firstMatch
    XCTAssertTrue(message.waitForExistence(timeout: 5))
    app.alerts.buttons["Close"].firstMatch.tap()
    atlas.tap()
    XCTAssertTrue(app.staticTexts["Plan the trip."].firstMatch.waitForExistence(timeout: 5))
    XCTAssertEqual(try Data(contentsOf: source), Data(original.utf8))
  }

  func testHoldMenu() throws {
    let file = try openBoard()
    atlas.press(forDuration: 0.8)
    app.buttons["Move to…"].firstMatch.tap()
    app.buttons["Done"].firstMatch.tap()
    try check(file, original.replacingOccurrences(of: "Backlog", with: "\"Done\""))
  }

  func testScrollingPagingAndDrawer() throws {
    _ = try openBoard()
    let board = app.scrollViews["kanban"].firstMatch
    let review = app.buttons["Review 1"].firstMatch
    let compact = !review.exists || !board.frame.contains(review.frame) || !review.isHittable
    let add = board.buttons["New"].firstMatch
    XCTAssertTrue(add.isHittable)
    XCTAssertGreaterThan(add.frame.minY, board.frame.midY)
    let footer = add.frame.minY
    if compact {
      let viewport = app.buttons["Board"].firstMatch.frame.maxX + 16 - board.frame.minX
      XCTAssertEqual(board.scrollViews.firstMatch.frame.width + 16, viewport * 0.8, accuracy: 2)
      XCTAssertLessThan(review.frame.minX, board.frame.minX + viewport)
    }
    let end = app.buttons["Zoo"].firstMatch
    if !end.exists || !end.isHittable {
      board.scrollViews.firstMatch.swipeUp()
      XCTAssertTrue(end.isHittable)
      XCTAssertTrue(add.isHittable)
      XCTAssertEqual(add.frame.minY, footer, accuracy: 1)
      board.scrollViews.firstMatch.swipeDown()
      XCTAssertTrue(atlas.isHittable)
    }
    if compact {
      board.swipeLeft()
      XCTAssertTrue(app.buttons["Review 1"].firstMatch.isHittable)
      board.swipeRight()
      XCTAssertTrue(atlas.isHittable)
      let edge = board.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.4))
      edge.press(
        forDuration: 0.05,
        thenDragTo: board.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.4)))
      XCTAssertTrue(app.buttons["Settings"].firstMatch.waitForExistence(timeout: 5))
    }
  }

  func testDragScrollsColumn() throws {
    let source = try openBoard()
    let board = app.scrollViews["kanban"].firstMatch
    let start = atlas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    let bottom = board.scrollViews.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98))
    start.press(forDuration: 0.6, thenDragTo: bottom, withVelocity: .slow, thenHoldForDuration: 2.5)
    XCTAssertTrue(app.buttons["Zoo"].firstMatch.isHittable)
    XCTAssertEqual(try Data(contentsOf: source), Data(original.utf8))
  }

  func testEdgeDropAndUndo() throws {
    let file = try openBoard(columns: ["Backlog", "Check", "Cook", "Copy", "Design", "Done"])
    let destination = boardEdge
    atlas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      .press(
        forDuration: 0.65, thenDragTo: destination, withVelocity: .slow, thenHoldForDuration: 18)
    try check(file, original.replacingOccurrences(of: "Backlog", with: "\"Done\""))
    XCTAssertTrue(app.buttons["Undo"].firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(atlas.isHittable)
    app.buttons["Undo"].firstMatch.tap()
    try check(file, original)
  }
}
#endif
