import XCTest

@MainActor
final class StandaloneFilesTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!

  override func setUpWithError() throws {
    continueAfterFailure = false
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    try "# Alpha".write(to: vault.appendingPathComponent("Alpha.md"), atomically: true, encoding: .utf8)
  }

  override func tearDownWithError() throws {
    app.terminate()
    if let vault { try FileManager.default.removeItem(at: vault) }
  }

  private func launch(_ path: String) {
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", path, "-defaultOpenMode", "reading"]
    app.launch()
  }

  private func waitForValue(_ value: String, on element: XCUIElement) {
    let check = expectation(for: NSPredicate(format: "value == %@", value), evaluatedWith: element)
    XCTAssertEqual(XCTWaiter.wait(for: [check], timeout: 5), .completed)
  }

  func testImageZoomAndFitDrawer() throws {
    let cover = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "thinking-in-systems", withExtension: "png", subdirectory: "vault/examples/bases/notes/covers"))
    try FileManager.default.copyItem(at: cover, to: vault.appendingPathComponent("Cover.png"))
    launch("Cover.png")
    let viewer = app.descendants(matching: .any)["imageViewer"]
    XCTAssertTrue(viewer.waitForExistence(timeout: 10))
    XCTAssertEqual(viewer.label, "Cover.png")
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Cover.png")
    func percent(_ scale: Double) -> String { scale.formatted(.percent.precision(.fractionLength(0))) }
    waitForValue(percent(1), on: viewer)
    viewer.pinch(withScale: 4, velocity: 3)
    let pinchedScale = try XCTUnwrap(viewer.value as? String)
    XCTAssertNotEqual(pinchedScale, percent(1))
    // The Library fixture is a vertical gradient. A vertical pan exposes
    // different pixels in the viewport even where a horizontal pan looks identical.
    let upper = viewer.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
    let lower = viewer.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.65))
    lower.press(forDuration: 0.1, thenDragTo: upper)
    XCTAssertEqual(viewer.value as? String, pinchedScale, "Panning must preserve zoom when the window chrome resizes.")
    let top = viewer.screenshot()
    upper.press(forDuration: 0.1, thenDragTo: lower)
    let bottom = viewer.screenshot()
    for (name, image) in [("cover-pan-up", top), ("cover-pan-down", bottom)] {
      let attachment = XCTAttachment(screenshot: image)
      attachment.name = name
      attachment.lifetime = .keepAlways
      add(attachment)
    }
    XCTAssertNotEqual(top.pngRepresentation, bottom.pngRepresentation)
    viewer.swipeRight()
    XCTAssertTrue(app.buttons["document.share"].isHittable)
    viewer.doubleTap()
    waitForValue(percent(1), on: viewer)
    viewer.doubleTap()
    waitForValue(percent(2.5), on: viewer)
    viewer.doubleTap()
    waitForValue(percent(1), on: viewer)
    if !app.buttons["toggleSidebar"].exists {
      viewer.swipeRight()
      XCTAssertTrue(app.buttons["closeSidebar"].waitForExistence(timeout: 5))
    }
  }

  func testPlainTextPreservesUTF16ByteOrderMark() throws {
    let url = vault.appendingPathComponent("Draft.txt")
    let bom = Data([0xff, 0xfe])
    try (bom + XCTUnwrap("café".data(using: .utf16LittleEndian))).write(to: url)
    launch("Draft.txt")
    let reader = app.textViews["noteReader"]
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    XCTAssertEqual(app.buttons["document.toggleEdit"].label, "Edit")
    let word = reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 33, dy: 27))
    word.tap()
    XCTAssertTrue(reader.exists)
    word.doubleTap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 10))
    XCTAssertEqual(editor.label, "Plain text source")
    XCTAssertFalse(app.buttons["editor.bold"].exists)
    editor.typeText("suite ")
    let edited = try XCTUnwrap(editor.value as? String)
    XCTAssertTrue(edited.contains("suite ") && edited.replacingOccurrences(of: "suite ", with: "") == "café")
    app.buttons["editor.done"].tap()
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 5))
    XCTAssertEqual(try Data(contentsOf: url), try bom + XCTUnwrap(edited.data(using: .utf16LittleEndian)))
  }

  func testDeepLinkReplacesHistoryAndReportsMissingFile() throws {
    let file = "Second Note.md"
    try "Second".write(to: vault.appendingPathComponent(file), atomically: true, encoding: .utf8)
    launch("Alpha.md")
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    func open(_ destination: String, vaultID: String) throws {
      var link = try XCTUnwrap(URLComponents(string: "datalith://open"))
      link.queryItems = [URLQueryItem(name: "vault", value: vaultID), URLQueryItem(name: "path", value: destination)]
      XCUIDevice.shared.system.open(try XCTUnwrap(link.url))
    }
    try open(file, vaultID: vault.lastPathComponent)
    let title = app.staticTexts["documentTitle"]
    let check = expectation(for: NSPredicate(format: "label == %@", "Second Note"), evaluatedWith: title)
    XCTAssertEqual(XCTWaiter.wait(for: [check], timeout: 5), .completed)
    XCTAssertFalse(app.buttons["back"].isEnabled)
    XCTAssertFalse(app.buttons["forward"].isEnabled)
    try open("Gone.md", vaultID: vault.path)
    XCTAssertTrue(
      app.staticTexts["Gone.md not found in " + vault.lastPathComponent].waitForExistence(timeout: 5))
    try open(file, vaultID: "Lost")
    XCTAssertTrue(app.staticTexts["Vault Lost isn't open on this device"].waitForExistence(timeout: 5))
  }

  /// A row's long press gives the core's file actions (Share is the bar's until the core's
  /// catalog places it in the sheet, S9).
  func testLongPressShowsTheFileActions() {
    launch("Alpha.md")
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    let row = app.buttons["Alpha.md"]
    if !row.isHittable { app.swipeRight() }
    row.press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    XCTAssertTrue(actions.buttons["file.copy_path"].exists)
  }
}
