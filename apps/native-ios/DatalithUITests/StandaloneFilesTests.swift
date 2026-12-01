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
    let size = CGSize(width: 300, height: 480)
    let cover = UIGraphicsImageRenderer(size: size).pngData { drawing in
      UIColor.systemIndigo.setFill()
      drawing.fill(CGRect(origin: .zero, size: size))
    }
    try cover.write(to: vault.appendingPathComponent("Cover.png"))
    launch("Cover.png")
    let viewer = app.descendants(matching: .any)["imageViewer"]
    XCTAssertTrue(viewer.waitForExistence(timeout: 10))
    XCTAssertEqual(viewer.label, "Cover.png")
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Cover.png")
    func percent(_ scale: Double) -> String { scale.formatted(.percent.precision(.fractionLength(0))) }
    waitForValue(percent(1), on: viewer)
    viewer.doubleTap()
    waitForValue(percent(2.5), on: viewer)
    viewer.doubleTap()
    waitForValue(percent(1), on: viewer)
    viewer.pinch(withScale: 2, velocity: 1.5)
    XCTAssertNotEqual(viewer.value as? String, percent(1))
    viewer.swipeRight()
    XCTAssertTrue(app.buttons["image.share"].isHittable)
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
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 10))
    XCTAssertEqual(editor.label, "Plain text source")
    XCTAssertFalse(app.buttons["editor.bold"].exists)
    editor.typeText("suite ")
    let edited = try XCTUnwrap(editor.value as? String)
    XCTAssertTrue(edited.contains("suite") && edited.contains("café"))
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
      app.open(try XCTUnwrap(link.url))
    }
    try open(file, vaultID: vault.lastPathComponent)
    let title = app.staticTexts["documentTitle"]
    let check = expectation(for: NSPredicate(format: "label == %@", "Second Note"), evaluatedWith: title)
    XCTAssertEqual(XCTWaiter.wait(for: [check], timeout: 5), .completed)
    XCTAssertFalse(app.buttons["back"].isEnabled)
    XCTAssertFalse(app.buttons["forward"].isEnabled)
    try open("Gone.md", vaultID: vault.path)
    XCTAssertTrue(app.staticTexts["File not found: Gone.md"].waitForExistence(timeout: 5))
    try open(file, vaultID: "Lost")
    XCTAssertTrue(app.staticTexts["Vault not found: Lost"].waitForExistence(timeout: 5))
  }

  func testLongPressSharePresentsSystemActivities() {
    launch("Alpha.md")
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    let row = app.buttons["tree.Alpha.md"]
    if !row.isHittable { app.swipeRight() }
    row.press(forDuration: 0.8)
    let share = app.buttons["Share…"]
    XCTAssertTrue(share.waitForExistence(timeout: 5))
    share.tap()
    XCTAssertTrue(app.descendants(matching: .any)["file.activities"].waitForExistence(timeout: 5))
  }
}
