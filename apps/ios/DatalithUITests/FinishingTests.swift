#if targetEnvironment(simulator)
import XCTest

final class FinishingTests: XCTestCase {
  let app = XCUIApplication()
  let vaultID = UUID().uuidString
  var root: URL { URL.temporaryDirectory.appending(path: vaultID + "/Field notes", directoryHint: .isDirectory) }

  func launch(file: String = "Atlas.md", source: String = "A short walk") throws {
    continueAfterFailure = false
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    addTeardownBlock { [root, app] in
      app.terminate()
      try FileManager.default.removeItem(at: root.deletingLastPathComponent())
    }
    try Data(source.utf8).write(to: root.appending(path: "Atlas.md"))
    try Data("A second note".utf8).write(to: root.appending(path: "Lake.md"))
    let recent = ["id": vaultID, "name": "Field notes", "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", vaultID,
                           "-lastFile:" + vaultID, file, "-showFiles", "NO"]
    app.launch()
  }

  func keep(_ name: String) {
    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = name
    capture.lifetime = .keepAlways
    add(capture)
  }

  func testExternalNavigationAndCopy() throws {
    try launch()
    XCTAssertTrue(app.buttons["fileTitle"].firstMatch.waitForExistence(timeout: 10))
    app.buttons["fileTitle"].firstMatch.tap()
    let copy = app.buttons["Copy Datalith link"].firstMatch
    XCTAssertTrue(copy.waitForExistence(timeout: 3))
    keep("link-menu")
    copy.tap()
    XCTAssertTrue(app.staticTexts["Datalith link copied"].waitForExistence(timeout: 3))
    keep("copied-link")
    app.open(try XCTUnwrap(URL(string: "datalith://open?vault=Field%20notes&path=Lake.md")))
    XCTAssertTrue(app.staticTexts["A second note"].waitForExistence(timeout: 8))
    XCTAssertFalse(app.textViews.firstMatch.exists)
    app.open(try XCTUnwrap(URL(string: "datalith://open?vault=Absent&path=Lake.md")))
    XCTAssertTrue(app.staticTexts["Deep link failed: unknown vault"].waitForExistence(timeout: 5))
    keep("unknown-vault")
    app.buttons["Close"].firstMatch.tap()
    app.open(try XCTUnwrap(URL(string: "datalith://open?vault=Field%20notes&path=..%2Foutside.md")))
    XCTAssertTrue(app.staticTexts["Invalid Datalith link"].waitForExistence(timeout: 5))
    XCTAssertEqual(try Data(contentsOf: root.appending(path: "Atlas.md")), Data("A short walk".utf8))
  }

  func testKeyboardSearch() throws {
    try launch()
    XCTAssertTrue(app.buttons["fileTitle"].firstMatch.waitForExistence(timeout: 10))
    app.typeKey("f", modifierFlags: [.command, .shift])
    XCTAssertTrue(app.textFields["Search"].firstMatch.waitForExistence(timeout: 5))
    keep("keyboard-search")
  }

  func testMobileGuideAndEmptyDocumentAppearance() throws {
    try launch(file: "absent")
    let appearance = XCUIDevice.shared.appearance
    defer { XCUIDevice.shared.appearance = appearance }
    for (name, flags) in [
      ("light", [String]()),
      ("dark", [String]()),
      ("large", ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"]),
    ] {
      XCUIDevice.shared.appearance = name == "dark" ? .dark : .light
      let args = app.launchArguments
      app.launchArguments = args + flags
      app.launch()
      try showEmptyDocument()
      keep("empty-" + name)
      app.launchArguments = ["-recents", "<5b5d>", "-lastVault", "documentation",
                             "-lastFile:documentation", "Welcome.md", "-showFiles", "NO"] + flags
      app.launch()
      let welcome = app.buttons["fileTitle"].firstMatch
      XCTAssertTrue(welcome.waitForExistence(timeout: 15))
      XCTAssertEqual(welcome.label, "Welcome")
      XCTAssertFalse(app.buttons["Edit"].firstMatch.exists)
      let guide = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "read-only vault")).firstMatch
      XCTAssertTrue(guide.waitForExistence(timeout: 8))
      keep("guide-" + name)
      app.launchArguments = args
    }
  }

  func testDarkEditorSurface() throws {
    try launch()
    let appearance = XCUIDevice.shared.appearance
    defer { XCUIDevice.shared.appearance = appearance }
    XCUIDevice.shared.appearance = .dark
    let edit = app.buttons["Edit"].firstMatch
    XCTAssertTrue(edit.waitForExistence(timeout: 15))
    edit.tap()
    XCTAssertTrue(app.textViews.firstMatch.waitForExistence(timeout: 8))
    keep("editor-dark")
  }

  @MainActor func testPanelAcrossAvailableDisplays() throws {
    try launch()
    let edit = app.buttons["Edit"].firstMatch
    XCTAssertTrue(edit.waitForExistence(timeout: 15))
    let device = XCUIDevice.shared
    let original = device.orientation
    defer { device.orientation = original }
    device.orientation = .landscapeLeft
    edit.tap()
    let format = app.buttons["Format"].firstMatch
    XCTAssertTrue(format.waitForExistence(timeout: 10))
    keep("writing-wide")
    format.tap()
    let keyboard = app.buttons["Show keyboard"].firstMatch
    XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
    keep("panel-wide")
    device.orientation = .portrait
    XCTAssertTrue(app.buttons["Heading 2"].firstMatch.waitForExistence(timeout: 10))
    keep("panel-before-return")
    let top = keyboard.frame.minY
    keyboard.tap()
    XCTAssertTrue(format.waitForExistence(timeout: 10))
    keep("keyboard-after-return")
    XCTAssertEqual(format.frame.minY, top, accuracy: 1)
    XCTAssertEqual(app.textViews.firstMatch.value as? String, "A short walk")
  }

  func testEmptyDocument() throws {
    try launch(file: "absent")
    try showEmptyDocument()
    keep("empty-document")
  }

  private func showEmptyDocument() throws {
    let window = app.windows.firstMatch
    let start = window.coordinate(withNormalizedOffset: .init(dx: 0.9, dy: 0.4))
    XCTAssertTrue(app.staticTexts["Files"].firstMatch.waitForExistence(timeout: 10)
      || app.staticTexts["Start writing"].firstMatch.exists)
    if app.staticTexts["Files"].firstMatch.exists && window.frame.width < 600 {
      start.tap()
      // SlidingDrawer keeps its contents mounted offscreen for the next edge pan.
      let files = app.staticTexts["Files"].firstMatch
      XCTAssertTrue(!files.exists || files.frame.maxX <= window.frame.minX)
      XCTAssertTrue(app.staticTexts["Start writing"].firstMatch.isHittable)
    }
    XCTAssertTrue(app.staticTexts["Start writing"].firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["Search"].firstMatch.exists)
    XCTAssertFalse(app.buttons["Edit"].firstMatch.exists)
  }
}
#endif

#if targetEnvironment(simulator)
extension FinishingTests {
  func testDocumentationKeepsCreateDisabled() {
    app.launchArguments = ["-recents", "<5b5d>", "-lastVault", "documentation",
                           "-lastFile:documentation", "Welcome.md", "-showFiles", "YES"]
    app.launch()
    defer { app.terminate() }
    XCTAssertTrue(app.buttons["fileTitle"].firstMatch.waitForExistence(timeout: 10))
    let window = app.windows.firstMatch
    if window.frame.width < 600 {
      let edge = window.coordinate(withNormalizedOffset: .init(dx: 0.01, dy: 0.5))
      edge.press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: .init(dx: 0.85, dy: 0.5)))
    }
    let create = app.buttons["Create"].firstMatch
    XCTAssertTrue(create.waitForExistence(timeout: 10))
    XCTAssertFalse(create.isEnabled)
    XCTAssertTrue(create.frame.intersects(app.windows.firstMatch.frame))
  }
}
#endif
