import XCTest

@MainActor
final class TodoShortcutTests: XCTestCase {
  private func launch(_ source: String, readOnly: Bool = false) throws -> (XCUIApplication, URL) {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    let file = vault.appendingPathComponent("Checklist.todotxt")
    try source.write(to: file, atomically: true, encoding: .utf8)
    if readOnly {
      try FileManager.default.setAttributes([.posixPermissions: 0o444], ofItemAtPath: file.path)
    }
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    let app = XCUIApplication()
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Checklist.todotxt"]
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    XCTAssertTrue(app.buttons["todo.row.0"].waitForExistence(timeout: 10))
    app.typeKey(.shift, modifierFlags: [])
    return (app, file)
  }

  private func onDisk(_ file: URL, contains bytes: String) {
    let saved = expectation(
      for: NSPredicate { _, _ in
        (try? String(contentsOf: file, encoding: .utf8))?.contains(bytes) == true
      }, evaluatedWith: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [saved], timeout: 5), .completed)
  }

  func testCommandNAndConsecutiveReturnsThenCommandF() throws {
    let (app, file) = try launch("Parent @home")
    app.typeKey("n", modifierFlags: .command)
    app.typeText("(B) Second +project\nThird\n")
    onDisk(file, contains: "Third")
    let text = try String(contentsOf: file, encoding: .utf8)
    XCTAssertTrue(text.contains("(B) "))
    XCTAssertTrue(text.contains(" Second +project"))
    app.typeKey("f", modifierFlags: .command)
    XCTAssertTrue(app.textFields["todo.search"].waitForExistence(timeout: 5))
    app.typeText("Second")
    XCTAssertEqual(app.textFields["todo.search"].value as? String, "Second")
  }

  func testOptionArrowsInTaskSheetAndSaveOnDismiss() throws {
    let (app, file) = try launch("Parent")
    app.buttons["todo.row.0"].tap()
    let none = app.buttons["todo.priority.none"]
    XCTAssertTrue(none.waitForExistence(timeout: 5))
    app.typeKey(.upArrow, modifierFlags: .option)
    XCTAssertTrue(app.buttons["todo.priority.E"].isSelected)
    app.typeKey(.downArrow, modifierFlags: .option)
    XCTAssertTrue(none.isSelected)
    app.typeKey(.downArrow, modifierFlags: .option)
    XCTAssertTrue(app.buttons["todo.priority.A"].isSelected)
    dismissSheet(app)
    onDisk(file, contains: "(A) Parent")
  }

  /// The sheet offers the priority steps as buttons too, as on Android.
  func testPriorityStepButtons() throws {
    let (app, file) = try launch("(B) Parent")
    app.buttons["todo.row.0"].tap()
    let up = app.buttons["todo.priority.up"]
    XCTAssertTrue(up.waitForExistence(timeout: 5))
    up.tap()
    XCTAssertTrue(app.buttons["todo.priority.A"].wait(for: \.isSelected, toEqual: true, timeout: 3))
    app.buttons["todo.priority.down"].tap()
    app.buttons["todo.priority.down"].tap()
    XCTAssertTrue(app.buttons["todo.priority.C"].wait(for: \.isSelected, toEqual: true, timeout: 3))
    dismissSheet(app)
    onDisk(file, contains: "(C) Parent")
  }

  /// A button of the task sheet, scrolled into view: the sheet opens at half height.
  private func sheetButton(_ app: XCUIApplication, _ label: String) -> XCUIElement {
    let button = app.buttons[label]
    XCTAssertTrue(button.waitForExistence(timeout: 5))
    let form = app.collectionViews["todo.taskForm"]
    for _ in 0..<4 where !button.isHittable { form.swipeUp() }
    return button
  }

  private func dismissSheet(_ app: XCUIApplication) {
    // Regular-width forms are floating sheets. A tap on the visible dimming area dismisses them.
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.3)).tap()
    // A sheet scrolled to full height covers that area: it is dragged down by its top.
    let form = app.collectionViews["todo.taskForm"]
    for _ in 0..<3 where !form.waitForNonExistence(timeout: 1) {
      let top = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: app.frame.midX, dy: form.frame.minY + 4))
      top.press(forDuration: 0.05, thenDragTo: top.withOffset(CGVector(dx: 0, dy: app.frame.height)))
    }
  }

  func testSubtaskDeleteAndUndoPersist() throws {
    let (app, file) = try launch("Parent\nNext")
    app.buttons["todo.check.0"].tap()
    onDisk(file, contains: "x ")
    app.buttons["todo.row.0"].tap()
    sheetButton(app, "Add subtask").tap()
    onDisk(file, contains: " New subtask")
    let field = app.descendants(matching: .any)["todo.description"].firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    app.typeText(" example")
    dismissSheet(app)
    onDisk(file, contains: "example")
    let before = try String(contentsOf: file, encoding: .utf8)
    app.buttons["todo.row.0"].tap()
    sheetButton(app, "Delete").tap()
    XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 5))
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "Next")
    app.buttons["Undo"].tap()
    onDisk(file, contains: before)
  }

  func testTourSubtaskSurvivesDeletingItsNewSibling() throws {
    if UIDevice.current.userInterfaceIdiom == .pad {
      let orientation = XCUIDevice.shared.orientation
      XCUIDevice.shared.orientation = .landscapeLeft
      addTeardownBlock { @MainActor in XCUIDevice.shared.orientation = orientation }
    }
    let source = "(C) Try the search with ⌘⇧F @guide\n    Or use Overview.base\n(D) Discover the formats\n"
    let (app, file) = try launch(source)
    app.buttons["todo.row.0"].tap()
    sheetButton(app, "Add subtask").tap()
    onDisk(file, contains: " New subtask")
    let inserted = try String(contentsOf: file, encoding: .utf8)
    let lines = inserted.components(separatedBy: "\n")
    // The new subtask goes first under its parent, at its sibling's indentation.
    XCTAssertTrue(lines[1].hasPrefix("    ") && lines[1].hasSuffix(" New subtask"))
    XCTAssertFalse(lines[1].hasPrefix("     "))
    XCTAssertEqual(lines[2], "    Or use Overview.base")
    let sheet = XCTAttachment(screenshot: app.screenshot())
    sheet.name = "New Tour subtask before scrolling"
    sheet.lifetime = .keepAlways
    add(sheet)
    let delete = app.buttons["Delete"]
    let form = app.collectionViews["todo.taskForm"]
    for _ in 0..<4 where !delete.isHittable { form.swipeUp() }
    XCTAssertTrue(delete.isHittable)
    delete.tap()
    onDisk(file, contains: "Or use Overview.base\n(D)")
    let restored = try String(contentsOf: file, encoding: .utf8)
    XCTAssertEqual(restored, source)
    let proof = XCTAttachment(string: inserted + "\n--- After deleting the new child ---\n" + restored)
    proof.name = "Tour disk contents"
    proof.lifetime = .keepAlways
    add(proof)
  }

  func testPillDisclosureFilterAndDateControls() throws {
    let source = "(F) 2026-01-03 Parent @home\n    (B) Child\nOther @office"
    let (app, file) = try launch(source)
    app.buttons["@office"].tap()
    XCTAssertFalse(app.buttons["todo.row.0"].exists)
    XCTAssertTrue(app.buttons["todo.row.2"].exists)
    app.buttons["Clear @office"].tap()

    app.buttons["Subtasks"].tap()
    XCTAssertTrue(app.buttons["todo.row.1"].waitForNonExistence(timeout: 5))
    app.buttons["Subtasks"].tap()
    XCTAssertTrue(app.buttons["todo.row.1"].waitForExistence(timeout: 5))

    app.buttons["todo.filter"].tap()
    app.buttons["Completed"].tap()
    dismissSheet(app)
    XCTAssertTrue(app.staticTexts["No tasks match"].waitForExistence(timeout: 5))
    XCTAssertTrue(app.textFields["todo.add"].exists)
    app.buttons["Clear Completed"].tap()
    app.buttons["todo.row.0"].tap()
    XCTAssertTrue(app.buttons["todo.priority.F"].isSelected)
    app.buttons["Clear date"].tap()
    dismissSheet(app)
    onDisk(file, contains: "(F) Parent @home")
    app.buttons["todo.row.0"].tap()
    app.buttons["Set date"].tap()
    XCTAssertTrue(app.datePickers.firstMatch.exists)
    dismissSheet(app)
    let date = DateFormatter()
    date.locale = Locale(identifier: "en_US_POSIX")
    date.dateFormat = "yyyy-MM-dd"
    onDisk(file, contains: "(F) " + date.string(from: Date()) + " Parent @home")
  }

  /// The row nearest the top of the list among those on screen.
  private func topRow(_ app: XCUIApplication) -> String? {
    app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "todo.row."))
      .allElementsBoundByIndex.filter(\.isHittable).min { $0.frame.minY < $1.frame.minY }?
      .identifier
  }

  /// S2 review, bug 9: a todo list comes back where it was left after a relaunch, as on Android.
  func testTheListComesBackWhereItWasLeftAfterARelaunch() throws {
    let source = (0..<80).map { "Task number \($0)" }.joined(separator: "\n")
    let (app, file) = try launch(source)
    for _ in 0..<3 { app.swipeUp(velocity: .slow) }
    XCTAssertFalse(app.buttons["todo.row.0"].isHittable)
    let top = try XCTUnwrap(topRow(app))
    // Settled, then the app goes to the background (where the core writes what it keeps) and is
    // ended there.
    Thread.sleep(forTimeInterval: 1.5)
    XCUIDevice.shared.press(.home)
    Thread.sleep(forTimeInterval: 2)
    app.terminate()
    app.launchArguments = ["-DatalithVault", file.deletingLastPathComponent().path]
    app.launch()
    let row = app.buttons[top]
    XCTAssertTrue(row.waitForExistence(timeout: 10))
    let back = expectation(for: NSPredicate { _, _ in row.isHittable }, evaluatedWith: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [back], timeout: 5), .completed)
    XCTAssertFalse(app.buttons["todo.row.0"].isHittable)
  }

  func testReadOnlyFileHasNoWritePath() throws {
    let (app, file) = try launch("Read only", readOnly: true)
    XCTAssertFalse(app.textFields["todo.add"].exists)
    XCTAssertFalse(app.buttons["todo.check.0"].isEnabled)
    app.buttons["todo.row.0"].tap()
    XCTAssertTrue(app.buttons["Delete"].waitForExistence(timeout: 5))
    XCTAssertFalse(app.buttons["Delete"].isEnabled)
    XCTAssertFalse(app.buttons["Add subtask"].isEnabled)
    XCTAssertFalse(app.buttons["todo.priority.A"].isEnabled)
    app.typeKey(.downArrow, modifierFlags: .option)
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "Read only")
  }
}
