import XCTest

/// The panes of a half-open foldable and of a wide window, in the app (PaneLayout's unit tests hold
/// the geometry). The simulator has no hinge: `-DatalithFold partial` gives one, folding across the
/// middle of the window's longer side, as the iPhone Duo does.
@MainActor
final class PostureTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!

  override func setUpWithError() throws {
    continueAfterFailure = false
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    try "# Fold\n\nA line to edit.\n\nAnother line.".write(
      to: vault.appendingPathComponent("Fold.md"), atomically: true, encoding: .utf8)
    try "# Other".write(to: vault.appendingPathComponent("Other.md"), atomically: true, encoding: .utf8)
  }

  override func tearDownWithError() throws {
    app.terminate()
    XCUIDevice.shared.orientation = .portrait
    if let vault { try FileManager.default.removeItem(at: vault) }
  }

  private func launch(fold: String?) {
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", "Fold.md", "-defaultOpenMode", "reading",
    ] + (fold.map { ["-DatalithFold", $0] } ?? [])
    app.launch()
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
  }

  private func capture(_ name: String) {
    let shot = XCTAttachment(screenshot: app.screenshot())
    shot.name = name
    shot.lifetime = .keepAlways
    add(shot)
  }

  /// Half open on a table: the note on the upper half, the sidebar on the lower one; editing, the
  /// keyboard on the lower half, the note and the editor's keys above the fold, clear of it.
  func testTabletopKeepsTheNoteAboveAndTheKeyboardAndItsKeysBelow() throws {
    try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "a phone-sized foldable")
    XCUIDevice.shared.orientation = .portrait
    launch(fold: "partial")
    let window = app.windows.firstMatch.frame
    let reader = app.textViews["note.reading"]
    let sidebar = app.otherElements["sidebar"]
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
    XCTAssertLessThanOrEqual(reader.frame.maxY, sidebar.frame.minY + 1, "the note runs under the fold")
    XCTAssertGreaterThan(sidebar.frame.minY, window.midY - 60)
    // Each pane keeps its half: no toggle, no drawer.
    XCTAssertFalse(app.buttons["sidebar.toggle"].exists)
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
    capture("tabletop-reading")

    reader.doubleTap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    // The simulator's hardware keyboard may stand in for the software one.
    let keyboard = app.keyboards.firstMatch
    // The lower half is the editing's: no sidebar there.
    let sidebarGone = sidebar.waitForNonExistence(timeout: 5)
    capture("tabletop-editing-sidebar")
    XCTAssertTrue(sidebarGone, "\(sidebar.frame) \(editor.frame) \(window)")
    let bar = app.descendants(matching: .any)["keyboard.bar"]
    let barShown = bar.waitForExistence(timeout: 5)
    capture("tabletop-editing-start")
    XCTAssertTrue(barShown)
    let placed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
      // At the end of the upper half, clear of the fold (injected across the window's middle),
      // the note ending above the keys.
      bar.frame.maxY <= window.midY - 16 + 1 && bar.frame.maxY >= window.midY - 60
        && editor.frame.maxY <= bar.frame.minY + 1
    }, object: nil)
    let result = XCTWaiter.wait(for: [placed], timeout: 3)
    capture("tabletop-editing")
    XCTAssertEqual(result, .completed,
                   "bar \(bar.frame), keyboard \(keyboard.frame), editor \(editor.frame), window \(window)")
    // The keys still edit, and ✓ goes back to reading.
    XCTAssertTrue(app.buttons["editor.done"].isHittable)
    app.buttons["editor.done"].tap()
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
  }

  /// Half open like a book: the sidebar on the left half, the content on the right one, at every
  /// moment; no toggle hides it and no swipe opens a drawer.
  func testBookKeepsTheSidebarOnTheLeftHalf() throws {
    try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "a phone-sized foldable")
    XCUIDevice.shared.orientation = .landscapeLeft
    launch(fold: "partial")
    let window = app.windows.firstMatch.frame
    try XCTSkipUnless(window.width > window.height, "the simulator did not turn sideways")
    let reader = app.textViews["note.reading"]
    let sidebar = app.otherElements["sidebar"]
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
    capture("book")
    XCTAssertLessThanOrEqual(sidebar.frame.maxX, reader.frame.minX + 1, "\(sidebar.frame) \(reader.frame) \(window)")
    XCTAssertGreaterThan(sidebar.frame.width, window.width * 0.35)
    XCTAssertFalse(app.buttons["sidebar.toggle"].exists)
    // A file opened from the left half shows on the right one, the sidebar staying.
    app.buttons["Other.md"].tap()
    XCTAssertTrue(app.staticTexts["documentTitle"].wait(for: \.label, toEqual: "Other", timeout: 5))
    capture("book-other")
    XCTAssertTrue(sidebar.exists)
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
  }

  /// A Duo open flat, upright: one pane, the sidebar a drawer that the swipe opens over the note.
  func testTheDuoOpenUprightOpensTheDrawerOnASwipe() throws {
    try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "a phone-sized foldable")
    XCUIDevice.shared.orientation = .portrait
    launch(fold: "flat")
    let window = app.windows.firstMatch.frame
    let reader = app.textViews["note.reading"]
    let sidebar = app.otherElements["sidebar"]
    XCTAssertFalse(sidebar.exists)
    XCTAssertFalse(app.buttons["sidebar.toggle"].exists)
    XCTAssertEqual(reader.frame.minX, window.minX, accuracy: 1)
    reader.swipeRight()
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["closeSidebar"].waitForExistence(timeout: 5))
    capture("open-upright-drawer")
    app.buttons["closeSidebar"].tap()
    XCTAssertTrue(sidebar.waitForNonExistence(timeout: 5))
  }

  /// A wide flat window (an iPad, a Duo open flat sideways): a swipe back over the docked sidebar
  /// collapses it, a swipe right brings it back.
  func testAWideWindowCollapsesTheSidebarOnASwipe() throws {
    if UIDevice.current.userInterfaceIdiom == .pad {
      launch(fold: nil)
    } else {
      XCUIDevice.shared.orientation = .landscapeLeft
      launch(fold: "flat")
      let window = app.windows.firstMatch.frame
      try XCTSkipUnless(window.width > window.height, "the simulator did not turn sideways")
    }
    let reader = app.textViews["note.reading"]
    let sidebar = app.otherElements["sidebar"]
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["sidebar.toggle"].exists)
    let docked = reader.frame.minX
    sidebar.swipeLeft()
    XCTAssertTrue(sidebar.waitForNonExistence(timeout: 5))
    XCTAssertLessThan(reader.frame.minX, docked)
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
    capture("wide-swiped-collapsed")
    reader.swipeRight()
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
    XCTAssertEqual(reader.frame.minX, docked, accuracy: 1)
  }

  /// A wide flat window (an iPad, a Duo open flat): the docked sidebar collapses on the content
  /// bar's toggle and comes back on it.
  func testAWideWindowCollapsesTheSidebarOnTheToggle() throws {
    try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "a tablet-sized window")
    launch(fold: nil)
    let reader = app.textViews["note.reading"]
    let sidebar = app.otherElements["sidebar"]
    let toggle = app.buttons["sidebar.toggle"]
    XCTAssertTrue(toggle.waitForExistence(timeout: 5))
    XCTAssertTrue(sidebar.exists)
    let docked = reader.frame.minX
    toggle.tap()
    XCTAssertTrue(sidebar.waitForNonExistence(timeout: 5))
    XCTAssertLessThan(reader.frame.minX, docked)
    capture("wide-collapsed")
    toggle.tap()
    XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
  }
}
