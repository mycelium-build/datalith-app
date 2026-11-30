import XCTest

@MainActor
final class NoteShortcutTests: XCTestCase {
  private func launchNote(editing: Bool) throws -> XCUIApplication {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    try "anchor".write(
      to: vault.appendingPathComponent("Shortcut.md"), atomically: true, encoding: .utf8)

    let app = XCUIApplication()
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", "Shortcut.md",
      "-defaultOpenMode", editing ? "editing" : "reading",
    ]
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    let initialView = app.textViews[editing ? "noteEditor" : "noteReader"]
    XCTAssertTrue(initialView.waitForExistence(timeout: 10))
    return app
  }

  private func checkInsertion(_ key: String, expected: String) throws {
    let app = try launchNote(editing: true)
    let editor = app.textViews["noteEditor"]
    editor.typeKey(key, modifierFlags: .command)
    let changed = expectation(for: NSPredicate(format: "value == %@", expected), evaluatedWith: editor)
    XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 5), .completed,
                   "Expected \(expected), found \(String(describing: editor.value))")
  }

  func testCommandBInsertsBoldDelimiters() throws {
    try checkInsertion("b", expected: "****anchor")
  }

  func testCommandIInsertsItalicDelimiters() throws {
    try checkInsertion("i", expected: "**anchor")
  }

  func testCommandKInsertsWikilinkDelimiters() throws {
    try checkInsertion("k", expected: "[[]]anchor")
  }

  func testCommandETogglesReadingAndEditing() throws {
    let app = try launchNote(editing: false)
    app.typeKey("e", modifierFlags: .command)
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeKey("e", modifierFlags: .command)
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 5))
  }

  func testEscapeReturnsToReading() throws {
    let app = try launchNote(editing: true)
    app.textViews["noteEditor"].typeKey(.escape, modifierFlags: [])
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 5))
  }
}
