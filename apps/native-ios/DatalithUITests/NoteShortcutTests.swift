import XCTest

@MainActor
final class NoteShortcutTests: XCTestCase {
  /// The note `launchNote` opened.
  private var note: URL?
  private func launchNote(
    editing: Bool, text: String = "anchor", hardwareKeyboard: Bool = true,
    arguments: [String] = []
  ) throws -> XCUIApplication {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    try text.write(
      to: vault.appendingPathComponent("Shortcut.md"), atomically: true, encoding: .utf8)

    for folder in ["North", "South"] {
      let directory = vault.appendingPathComponent(folder)
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
      try "Shared needle in \(folder)/Atlas.md".write(
        to: directory.appendingPathComponent("Atlas.md"), atomically: true, encoding: .utf8)
    }

    let app = XCUIApplication()
    app.launchArguments =
      [
        "-DatalithVault", vault.path, "-DatalithDocument", "Shortcut.md",
        "-defaultOpenMode", editing ? "editing" : "reading",
      ] + arguments
    note = vault.appendingPathComponent("Shortcut.md")
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    let initialView = editing ? app.textViews["noteEditor"] : app.buttons["note.edit"]
    XCTAssertTrue(initialView.waitForExistence(timeout: 10))
    // A note opened in editing by the setting keeps the keyboard down (the core's EditorStart):
    // a tap focuses the editor.
    if editing { initialView.tap() }
    // A synthesized key switches iPadOS to its hardware keyboard. Touch-only
    // tests need the software keyboard to stay in place for the first double tap.
    if hardwareKeyboard {
      app.typeKey(.shift, modifierFlags: [])
      // The tap put the caret where it landed: back to the start, as the tests expect.
      if editing { initialView.typeKey(.upArrow, modifierFlags: .command) }
    }
    return app
  }

  private func checkInsertion(_ key: String, delimiters: String) throws {
    let app = try launchNote(editing: true)
    let editor = app.textViews["noteEditor"]
    // typeText uses text injection. A printable hardware key verifies that the
    // simulator is delivering physical key events to this particular editor.
    editor.typeKey("1", modifierFlags: [])
    XCTAssertEqual(editor.value as? String, "1anchor")
    editor.typeKey(key, modifierFlags: .command)
    let expected = "1" + delimiters + "anchor"
    let changed = expectation(for: NSPredicate(format: "value == %@", expected), evaluatedWith: editor)
    XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 5), .completed,
                   "Expected \(expected), found \(String(describing: editor.value))")
  }

  private func pressHardwareKey(_ key: UIKeyboardHIDUsage) throws {
    try XCUIDevice.shared.pressKeyboardUsage(UInt32(key.rawValue))
  }

  func testFirstReturnKeepsTheSettledReaderAtLargestType() throws {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    let file = "Review Fixture.md"
    let text =
      "# Review Fixture\n\n"
      + (1...80).map {
        "Paragraph \($0). The quick brown fox jumps over the lazy dog. "
          + "This line gives the reading and editing views room to scroll.\n\n"
      }.joined()
    try text.write(to: vault.appendingPathComponent(file), atomically: true, encoding: .utf8)
    let app = XCUIApplication()
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", file, "-defaultOpenMode", "reading",
      "-UIPreferredContentSizeCategoryName",
      UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue,
    ]
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(reader.waitForExistence(timeout: 10))
    let point = reader.coordinate(withNormalizedOffset: CGVector(dx: 0.44, dy: 0.88))
    point.press(
      forDuration: 0.05, thenDragTo: point.withOffset(CGVector(dx: 0, dy: -399)),
      withVelocity: XCUIGestureVelocity(887), thenHoldForDuration: 0)

    // Compare the rendered lines away from the scroll indicator and system bars.
    func pixels() throws -> Data {
      let image = try XCTUnwrap(reader.screenshot().image.cgImage)
      let crop = CGRect(
        x: image.width / 8, y: image.height / 4,
        width: image.width * 3 / 4, height: image.height / 2)
      let body = try XCTUnwrap(image.cropping(to: crop))
      return try XCTUnwrap(UIImage(cgImage: body).pngData())
    }
    var before = try pixels()
    var stable = false
    for _ in 0..<12 {
      RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.25))
      let next = try pixels()
      if next == before { stable = true; break }
      before = next
    }
    XCTAssertTrue(stable, "The reference image must be taken after deceleration.")
    point.doubleTap()
    let done = app.buttons["editor.done"]
    XCTAssertTrue(done.waitForExistence(timeout: 5))
    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = "First edit at largest type"
    attachment.lifetime = .keepAlways
    add(attachment)
    done.tap()
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    XCTAssertTrue(try pixels() == before, "The reader's visible lines moved on the first return.")
  }

  func testFormattingBarTogglesDoubleTappedWord() throws {
    let app = try launchNote(editing: true, text: "Formatting", hardwareKeyboard: false)
    let editor = app.textViews["noteEditor"]
    let word = editor.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 42, dy: 28))
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    word.tap()
    for (control, marker) in [("bold", "**"), ("italic", "*")] {
      word.doubleTap()
      let button = app.buttons["editor." + control]
      button.tap()
      XCTAssertEqual(editor.value as? String, marker + "Formatting" + marker)
      button.tap()
      XCTAssertEqual(editor.value as? String, "Formatting")
    }
  }

  func testCommandBInsertsBoldDelimiters() throws {
    try checkInsertion("b", delimiters: "****")
  }

  func testCommandIInsertsItalicDelimiters() throws {
    try checkInsertion("i", delimiters: "**")
  }

  func testCommandKInsertsWikilinkDelimiters() throws {
    try checkInsertion("k", delimiters: "[[]]")
  }

  func testEditButtonAndKeyboardDismissalShowReadAndShare() throws {
    let app = try launchNote(editing: false, hardwareKeyboard: false)
    let toggle = app.buttons["note.edit"]
    XCTAssertEqual(toggle.label, "Edit")
    toggle.tap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    // The core's keyboard bar over the keyboard, ✓ pinned in it.
    let bar = app.descendants(matching: .any)["keyboard.bar"]
    XCTAssertTrue(bar.waitForExistence(timeout: 5))
    XCTAssertTrue(bar.buttons["editor.done"].isHittable)
    let start = editor.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
    let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98))
    start.press(forDuration: 0.05, thenDragTo: end)
    // The keyboard is down: the core's bar is back, with Read in Edit's place.
    let read = app.buttons["note.read"]
    XCTAssertTrue(read.waitForExistence(timeout: 5))
    XCTAssertEqual(read.label, "Read")
    XCTAssertTrue(app.buttons["content.share"].isHittable)
    read.tap()
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
  }

  func testSingleTapReadsAndDoubleTapInsertsInsideMarkdownWord() throws {
    let app = try launchNote(editing: false, text: "**abcdefghij**", hardwareKeyboard: false)
    let reader = app.textViews["note.reading"]
    let word = reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 58, dy: 27))
    word.tap()
    XCTAssertTrue(reader.exists)
    word.doubleTap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeText("9")
    let result = try XCTUnwrap(editor.value as? String)
    XCTAssertTrue(result.hasPrefix("**a") && result.hasSuffix("j**"))
    XCTAssertEqual(result.replacingOccurrences(of: "9", with: ""), "**abcdefghij**")
    XCTAssertTrue(result.contains("9"))
    app.buttons["editor.done"].tap()
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
  }

  func testSingleTapFollowsWikilink() throws {
    let app = try launchNote(editing: false, text: "[[North/Atlas|Open Atlas]]", hardwareKeyboard: false)
    let reader = app.descendants(matching: .any)["note.reading"].firstMatch
    reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 44, dy: 27)).tap()
    XCTAssertTrue(app.buttons["nav.back"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Atlas")
    XCTAssertFalse(app.textViews["noteEditor"].exists)
  }

  func testCommandETogglesReadingAndEditing() throws {
    let app = try launchNote(editing: false)
    app.typeKey("e", modifierFlags: .command)
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeKey("e", modifierFlags: .command)
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
  }

  func testEscapeReturnsToReading() throws {
    let app = try launchNote(editing: true)
    try pressHardwareKey(.keyboardEscape)
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    try pressHardwareKey(.keyboardEscape)
    XCTAssertTrue(reader.exists)
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Shortcut")
  }

  func testSearchShortcutsAndExplicitSelection() throws {
    let app = try launchNote(editing: false)
    let field = app.textFields["search.field"]
    app.typeKey("k", modifierFlags: .command)
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["recent.Shortcut.md"].exists)
    // Check delivery to the newly focused field before sending the unscoped HID Escape.
    field.typeKey("1", modifierFlags: [])
    XCTAssertEqual(field.value as? String, "1")
    try pressHardwareKey(.keyboardEscape)
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
    XCTAssertFalse(field.exists)
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 3))

    app.typeKey("f", modifierFlags: [.command, .shift])
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    field.typeText("needle")
    let rows = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'result.'"))
    XCTAssertTrue(rows.element(boundBy: 1).waitForExistence(timeout: 5))
    let first = rows.element(boundBy: 0)
    XCTAssertFalse(first.isSelected)
    field.typeKey(.downArrow, modifierFlags: [])
    XCTAssertTrue(first.isSelected)
    field.typeKey(.downArrow, modifierFlags: [])
    XCTAssertTrue(rows.element(boundBy: 1).isSelected)
    field.typeKey(.upArrow, modifierFlags: [])
    XCTAssertTrue(first.isSelected)
    let path = String(first.identifier.dropFirst("result.".count))
    try pressHardwareKey(.keyboardReturnOrEnter)
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
    XCTAssertTrue((app.textViews["note.reading"].value as? String)?.contains(path) == true)
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Atlas")
    XCTAssertFalse(app.buttons["nav.back"].isEnabled)
    XCTAssertFalse(app.buttons["nav.forward"].isEnabled)
  }

  func testReturnWithNoSelectionDismissesKeyboardOnly() throws {
    let app = try launchNote(editing: false)
    app.typeKey("k", modifierFlags: .command)
    let field = app.textFields["search.field"]
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["recent.Shortcut.md"].exists)
    field.typeText("anchor")
    let row = app.buttons["result.Shortcut.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 5))
    // The results of the whole query, once its debounce ran out.
    let matched = expectation(for: NSPredicate { _, _ in row.label.contains("anchor") }, evaluatedWith: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [matched], timeout: 5), .completed)
    try pressHardwareKey(.keyboardReturnOrEnter)
    XCTAssertTrue(row.exists)
    // The field resigns: the keyboard goes once its dismissal has played.
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 3))
    XCTAssertTrue(row.exists)
  }

  /// S2I review, rewritten for S3I (the core saves notes now; `-slowWrites` was the old app's
  /// own save loop): an Undo made after the autosave wrote is saved too. ⌘Z is the text view's
  /// own undo manager; the core sees the undone text like any other change.
  func testUndoAfterTheAutosaveIsSaved() throws {
    let app = try launchNote(editing: true, text: "Meet at 3")
    let file = try XCTUnwrap(note)
    let editor = app.textViews["noteEditor"]
    editor.typeKey(.downArrow, modifierFlags: .command)
    editor.typeKey("4", modifierFlags: [])
    XCTAssertEqual(editor.value as? String, "Meet at 34")
    func onDisk(_ text: String, timeout: TimeInterval) -> Bool {
      let written = expectation(
        for: NSPredicate { _, _ in (try? String(contentsOf: file, encoding: .utf8)) == text },
        evaluatedWith: nil)
      return XCTWaiter.wait(for: [written], timeout: timeout) == .completed
    }
    XCTAssertTrue(onDisk("Meet at 34", timeout: 5), "the autosave writes the edit")
    editor.typeKey("z", modifierFlags: .command)
    XCTAssertEqual(editor.value as? String, "Meet at 3")
    XCTAssertTrue(onDisk("Meet at 3", timeout: 5), "the Undo is saved after it")
    editor.typeKey("z", modifierFlags: [.command, .shift])
    XCTAssertEqual(editor.value as? String, "Meet at 34")
    XCTAssertTrue(onDisk("Meet at 34", timeout: 5), "and the Redo")
  }

  /// Return is the core's list rule (S3I), applied as one undo step of the text view: the bar's
  /// Undo takes it back and Redo brings it again.
  func testHardwareReturnContinuesTheListAsOneUndoStep() throws {
    let app = try launchNote(editing: true, text: "- eggs")
    let editor = app.textViews["noteEditor"]
    editor.typeKey(.downArrow, modifierFlags: .command)
    try pressHardwareKey(.keyboardReturnOrEnter)
    let continued = expectation(
      for: NSPredicate(format: "value == %@", "- eggs\n- "), evaluatedWith: editor)
    XCTAssertEqual(XCTWaiter.wait(for: [continued], timeout: 5), .completed)
    let undo = app.buttons["editor.undo"]
    XCTAssertTrue(undo.wait(for: \.isEnabled, toEqual: true, timeout: 5))
    undo.tap()
    XCTAssertEqual(editor.value as? String, "- eggs")
    let redo = app.buttons["editor.redo"]
    XCTAssertTrue(redo.wait(for: \.isEnabled, toEqual: true, timeout: 5))
    redo.tap()
    XCTAssertEqual(editor.value as? String, "- eggs\n- ")
  }

  /// A wiki link being typed: the core's suggestions replace the bar's keys, ✓ stays, and a chip
  /// puts the link's shortest target in place.
  func testASuggestionChipCompletesTheWikiLink() throws {
    let app = try launchNote(editing: true, text: "", hardwareKeyboard: false)
    let editor = app.textViews["noteEditor"]
    editor.typeText("See [[Atl")
    let chips = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'suggestion.'"))
    XCTAssertTrue(chips.firstMatch.waitForExistence(timeout: 5))
    XCTAssertEqual(chips.count, 2)
    XCTAssertFalse(app.buttons["editor.bold"].exists)
    XCTAssertTrue(app.buttons["editor.done"].exists)
    chips.element(boundBy: 0).tap()
    let value = try XCTUnwrap(editor.value as? String)
    XCTAssertTrue(
      value == "See [[North/Atlas]]" || value == "See [[South/Atlas]]", "found \(value)")
    XCTAssertTrue(app.buttons["editor.bold"].waitForExistence(timeout: 5))
  }
}
