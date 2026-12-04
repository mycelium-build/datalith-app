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
}
