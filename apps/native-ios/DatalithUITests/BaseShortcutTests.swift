import XCTest

@MainActor
final class BaseShortcutTests: XCTestCase {
  private func launchBase() throws -> XCUIApplication {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    try """
    views:
      - type: table
        name: Books
        order: [file.name, rating, read]
      - type: list
        name: Queue
        order: [file.name, rating]
    """.write(to: vault.appendingPathComponent("Library.base"), atomically: true, encoding: .utf8)
    try "---\nrating: 3\nread: false\n---\nBody".write(
      to: vault.appendingPathComponent("Book.md"), atomically: true, encoding: .utf8)
    let app = XCUIApplication()
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Library.base"]
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    XCTAssertTrue(app.staticTexts["base.view"].waitForExistence(timeout: 10))
    app.typeKey(.shift, modifierFlags: [])
    return app
  }

  func testCycleBothDirectionsAndToggleDefinition() throws {
    let app = try launchBase()
    let picker = app.staticTexts["base.view"]
    XCTAssertEqual(picker.label, "Books")
    app.typeKey(.leftArrow, modifierFlags: [.command, .option])
    XCTAssertEqual(picker.label, "Queue")
    app.typeKey(.rightArrow, modifierFlags: [.command, .option])
    XCTAssertEqual(picker.label, "Books")
    app.typeKey("e", modifierFlags: .command)
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    XCTAssertEqual(editor.label, "YAML definition")
    editor.typeKey("e", modifierFlags: .command)
    XCTAssertTrue(picker.waitForExistence(timeout: 5))
    XCTAssertEqual(picker.label, "Books")
  }

  func testCellEscapeReturnAndValidation() throws {
    let app = try launchBase()
    let rating = app.buttons["rating, 3"].firstMatch
    XCTAssertTrue(rating.waitForExistence(timeout: 5))
    rating.tap()
    let editor = app.textFields["base.cellEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeText("7")
    try XCUIDevice.shared.pressKeyboardUsage(UInt32(UIKeyboardHIDUsage.keyboardEscape.rawValue))
    XCTAssertTrue(rating.exists)
    rating.tap()
    editor.typeText("x")
    try XCUIDevice.shared.pressKeyboardUsage(
      UInt32(UIKeyboardHIDUsage.keyboardReturnOrEnter.rawValue))
    XCTAssertTrue(app.staticTexts["Enter a valid number"].waitForExistence(timeout: 5))
    try XCUIDevice.shared.pressKeyboardUsage(UInt32(UIKeyboardHIDUsage.keyboardDeleteOrBackspace.rawValue))
    editor.typeText("8")
    try XCUIDevice.shared.pressKeyboardUsage(
      UInt32(UIKeyboardHIDUsage.keyboardReturnOrEnter.rawValue))
    XCTAssertTrue(app.buttons["rating, 8"].waitForExistence(timeout: 5))
    app.buttons["read, false"].tap()
    XCTAssertTrue(app.buttons["read, true"].waitForExistence(timeout: 5))
  }

  func testListCommitsWhenTappingTheViewHeader() throws {
    let app = try launchBase()
    app.typeKey(.rightArrow, modifierFlags: [.command, .option])
    XCTAssertTrue(app.staticTexts["base.view"].wait(for: \.label, toEqual: "Queue", timeout: 5))
    let frame = app.staticTexts["base.view"].frame
    let header = app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: frame.midX, dy: frame.midY))
    let rating = app.buttons["rating, 3"].firstMatch
    XCTAssertTrue(rating.waitForExistence(timeout: 5))
    rating.tap()
    let editor = app.textFields["base.cellEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeText("9")
    header.tap()
    XCTAssertTrue(app.buttons["rating, 9"].waitForExistence(timeout: 5))
    XCTAssertFalse(editor.exists)
  }

  /// A grouped table keeps each row's cells beside its title, long titles and headings included
  /// (X3: "Cal Newport" faced the next row's title).
  func testGroupedTableCellsStayOnTheirRow() throws {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    try """
    filters: 'file.ext == "md"'
    views:
      - type: table
        name: Shelf
        groupBy: {property: status, direction: ASC}
        order: [file.name, author, status]
        summaries: {author: Filled}
    """.write(to: vault.appendingPathComponent("Shelf.base"), atomically: true, encoding: .utf8)
    let books = [
      ("A very long book title that wraps over lines", "Ann", "backlog"),
      ("Short", "Bob", "done"), ("Another quite long title for a book", "Cid", "done"),
      ("Last", "Dee", "reading"),
    ]
    for (name, author, status) in books {
      try "---\nauthor: \(author)\nstatus: \(status)\n---\n".write(
        to: vault.appendingPathComponent(name + ".md"), atomically: true, encoding: .utf8)
    }
    let app = XCUIApplication()
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Shelf.base"]
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    XCTAssertTrue(app.staticTexts["base.view"].waitForExistence(timeout: 10))
    for (name, author, _) in books {
      let title = app.buttons["base.row." + name + ".md"]
      XCTAssertTrue(title.waitForExistence(timeout: 5), name)
      let cell = app.buttons["author, " + author].firstMatch
      XCTAssertTrue(cell.exists, author)
      XCTAssertEqual(cell.frame.midY, title.frame.midY, accuracy: 4, name)
    }
  }

  /// The sample vault's Library, its first view the grouped "Library by status".
  private func launchLibrary(_ arguments: [String] = []) throws -> XCUIApplication {
    continueAfterFailure = false
    let sample = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "vault", withExtension: nil))
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.copyItem(at: sample, to: vault)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    let app = XCUIApplication()
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "examples/bases/Library.base",
                           "-defaultOpenMode", "reading"] + arguments
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    XCTAssertTrue(app.staticTexts["base.view"].waitForExistence(timeout: 10))
    XCTAssertEqual(app.staticTexts["base.view"].label, "Library by status")
    return app
  }

  private func capture(_ app: XCUIApplication, _ name: String) {
    let shot = XCTAttachment(screenshot: app.screenshot())
    shot.name = name
    shot.lifetime = .keepAlways
    add(shot)
  }

  /// At the largest text size the grouped table's column labels keep their words whole, and its
  /// first row shows on the first screen under the group's summary (re-check 9ffd62d1: "Autho|r",
  /// and a summary taller than the screen).
  func testGroupedTableAtLargestTextKeepsWordsAndShowsFirstRow() throws {
    let app = try launchLibrary(
      ["-UIPreferredContentSizeCategoryName", UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue])
    let title = app.staticTexts["Title"].firstMatch
    XCTAssertTrue(title.waitForExistence(timeout: 5))
    let row = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'base.row.'")).firstMatch
    XCTAssertTrue(row.waitForExistence(timeout: 5))
    capture(app, "table-max")
    for word in ["Author", "Status", "Rating"] {
      let label = app.staticTexts[word].firstMatch
      XCTAssertTrue(label.exists, word)
      // One word, one line: as tall as the one-line "Title", and at least as wide.
      XCTAssertLessThan(label.frame.height, title.frame.height * 1.4, word)
      XCTAssertGreaterThanOrEqual(label.frame.width, title.frame.width, word)
    }
    let window = app.windows.firstMatch.frame
    XCTAssertLessThan(row.frame.maxY, window.maxY - 60, "The first row is under the first screen.")
  }

  /// A cell edited near the bottom of the table comes up over the keyboard (re-check 9ffd62d1).
  func testEditedCellNearTheBottomStaysOverTheKeyboard() throws {
    let app = try launchLibrary()
    let cells = app.buttons.matching(NSPredicate(format: "label BEGINSWITH[c] 'status, '"))
    XCTAssertTrue(cells.firstMatch.waitForExistence(timeout: 5))
    let window = app.windows.firstMatch.frame
    let low = cells.allElementsBoundByIndex
      .filter { $0.isHittable && $0.frame.midY > window.height * 0.6 && $0.frame.maxY < window.maxY - 60 }
      .max { $0.frame.midY < $1.frame.midY }
    let cell = try XCTUnwrap(low, "No status cell in the screen's lower part.")
    cell.tap()
    let editor = app.textFields["base.cellEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    let keyboard = app.keyboards.firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
    let above = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
      editor.frame.maxY <= keyboard.frame.minY && editor.frame.minY >= window.minY
    }, object: nil)
    let result = XCTWaiter.wait(for: [above], timeout: 3)
    capture(app, "cell-keyboard")
    XCTAssertEqual(result, .completed, "The edited cell is under the keyboard.")
  }
}
