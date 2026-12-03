import XCTest

/// Journeys the S1 review walked on Android and found broken, checked on iOS through the running
/// app on the core: the same function in the same place on both apps.
@MainActor
final class JourneyTests: XCTestCase {
  private let app = XCUIApplication()

  private func vault(_ files: [String: String]) throws -> URL {
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
    for (name, text) in files {
      try text.write(to: vault.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }
    return vault
  }

  private func launch(_ vault: URL, _ document: String) {
    continueAfterFailure = false
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", document, "-defaultOpenMode", "reading",
    ]
    app.launch()
    addTeardownBlock { @MainActor in self.app.terminate() }
  }

  private func reveal() {
    if !app.buttons["settings.open"].isHittable { app.swipeRight() }
    XCTAssertTrue(app.buttons["settings.open"].waitForExistence(timeout: 4))
  }

  private func open(link vault: String, _ path: String) throws {
    var link = try XCTUnwrap(URLComponents(string: "datalith://open"))
    link.queryItems = [URLQueryItem(name: "vault", value: vault), URLQueryItem(name: "path", value: path)]
    XCUIDevice.shared.system.open(try XCTUnwrap(link.url))
  }

  private var title: XCUIElement { app.staticTexts["documentTitle"] }

  /// Bug 1: a task's Undo dies with its vault.
  func testTaskUndoDiesWithItsVault() throws {
    let a = try vault(["Checklist.todotxt": "One\nTwo"])
    launch(a, "Checklist.todotxt")
    XCTAssertTrue(app.buttons["todo.row.0"].waitForExistence(timeout: 10))
    app.buttons["todo.row.0"].tap()
    app.buttons["Delete"].tap()
    XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 5))
    reveal()
    app.buttons["vault.switch"].tap()
    let documentation = app.buttons["vault.documentation"]
    // Earlier runs leave recent vaults above it: scroll to it.
    XCTAssertTrue(app.buttons["sheet.vaults.recent"].firstMatch.waitForExistence(timeout: 4))
    for _ in 0..<4 where !documentation.isHittable { app.collectionViews.firstMatch.swipeUp() }
    XCTAssertTrue(documentation.isHittable)
    documentation.tap()
    XCTAssertTrue(app.buttons["Undo"].waitForNonExistence(timeout: 3), "the Undo outlived its vault")
    XCTAssertEqual(
      try String(contentsOf: a.appendingPathComponent("Checklist.todotxt"), encoding: .utf8), "Two")
  }

  /// Bug 2: Back after renaming the file it leads to opens the renamed file.
  func testBackFollowsARename() throws {
    let folder = try vault(["A.md": "[[B|Open B]]", "B.md": "Bee"])
    launch(folder, "A.md")
    let reader = app.descendants(matching: .any)["noteReader"].firstMatch
    XCTAssertTrue(reader.waitForExistence(timeout: 10))
    reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 30, dy: 27)).tap()
    XCTAssertTrue(app.buttons["back"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
    XCTAssertTrue(title.wait(for: \.label, toEqual: "B", timeout: 5))
    reveal()
    let row = app.buttons["A.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    row.press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    actions.buttons["file.rename"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Hello\n")
    XCTAssertTrue(name.waitForNonExistence(timeout: 5))
    if app.buttons["closeSidebar"].exists { app.buttons["closeSidebar"].tap() } else { app.swipeLeft() }
    XCTAssertTrue(app.buttons["back"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
    app.buttons["back"].tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Hello", timeout: 5))
  }

  /// Bug 3: a link to a vault that is not on the device offers Open folder…, which opens the
  /// folder picker; a link into the documentation opens it on its file, with a folder open.
  func testLinksOpenFromAnyScreenAndRecover() throws {
    let folder = try vault(["A.md": "Alpha"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    try open(link: "Lost", "Note.md")
    XCTAssertTrue(app.staticTexts["Vault Lost isn't open on this device"].waitForExistence(timeout: 5))
    let recover = app.buttons["Open folder…"]
    XCTAssertTrue(recover.waitForExistence(timeout: 3))
    recover.tap()
    XCTAssertTrue(recover.waitForNonExistence(timeout: 3))
    // The system folder picker.
    let picker = app.navigationBars.buttons["Cancel"]
    XCTAssertTrue(picker.waitForExistence(timeout: 10))
    picker.tap()
    try open(link: "Datalith Documentation", "formats/Markdown.md")
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Markdown", timeout: 10))
  }

  /// Bug 5: a kanban card's long press offers the board's actions and the card file's own.
  func testKanbanCardOffersItsFileActions() throws {
    let board = "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Board\n"
      + "    groupBy: {property: status, direction: ASC}\n    order: [file.name, status]\n"
    let folder = try vault([
      "Overview.base": board, "Atlas.md": "---\nstatus: backlog\n---\n",
      "Birch.md": "---\nstatus: reading\n---\n",
    ])
    launch(folder, "Overview.base")
    let card = app.buttons["kanban.card.Atlas.md"]
    XCTAssertTrue(card.waitForExistence(timeout: 12))
    card.press(forDuration: 0.8)
    XCTAssertTrue(app.buttons["kanban.move.reading"].waitForExistence(timeout: 3))
    for key in ["file.rename", "file.move", "file.duplicate", "file.copy_path", "file.delete"] {
      XCTAssertTrue(app.buttons[key].exists, key)
    }
    app.buttons["file.rename"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 5))
    XCTAssertEqual(name.value as? String, "Atlas.md")
  }

  /// Difference 12: the vault's name opens the switcher, as its chevron does.
  func testVaultNameOpensTheSwitcher() throws {
    let folder = try vault(["A.md": "Alpha"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    reveal()
    app.staticTexts[folder.lastPathComponent].firstMatch.tap()
    XCTAssertTrue(app.buttons["sheet.vaults.recent"].firstMatch.waitForExistence(timeout: 4))
  }
}
