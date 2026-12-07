import GameController
import XCTest

@MainActor
final class SidebarToolbarTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!

  override func setUpWithError() throws {
    continueAfterFailure = false
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let folder = vault.appendingPathComponent("Work")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try "Original".write(to: folder.appendingPathComponent("Original.md"), atomically: true, encoding: .utf8)
    try "[[Work/Original]]".write(to: vault.appendingPathComponent("Ref.md"), atomically: true, encoding: .utf8)
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Work/Original.md", "-defaultOpenMode", "reading"]
  }

  override func tearDownWithError() throws {
    app.terminate()
    if let vault { try FileManager.default.removeItem(at: vault) }
  }

  private func reveal() {
    if !app.buttons["settings.open"].isHittable { app.swipeOpenDrawer() }
    XCTAssertTrue(app.buttons["settings.open"].waitForExistence(timeout: 4))
  }

  private func launch() {
    app.launch()
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.buttons["content.share"].isHittable)
    reveal()
  }

  func testCreateInSelectedFolderThenRenameAndRewriteLink() throws {
    launch()
    app.buttons["file.rename"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Renamed\n")
    XCTAssertTrue(name.waitForNonExistence(timeout: 5))
    XCTAssertTrue(FileManager.default.fileExists(atPath: vault.appendingPathComponent("Work/Renamed.md").path))
    XCTAssertTrue(try String(contentsOf: vault.appendingPathComponent("Ref.md"), encoding: .utf8).contains("Renamed"))
    reveal()
    app.buttons["file.new_note"].tap()
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Child\n")
    // A new note opens in editing, keyboard up (spec §5.12).
    XCTAssertTrue(app.textViews["noteEditor"].waitForExistence(timeout: 5))
    XCTAssertTrue(FileManager.default.fileExists(atPath: vault.appendingPathComponent("Work/Child.md").path))
  }

  func testLargestTypeToolbarAndLongPress() {
    app.launchArguments += ["-UIPreferredContentSizeCategoryName", UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue]
    launch()
    let buttons = ["file.new_note", "file.new_folder", "file.rename", "settings.open"].map { app.buttons[$0] }
    for item in buttons {
      XCTAssertTrue(item.isHittable)
      // Accessibility converts window coordinates through floating-point transforms.
      let scale = UIScreen.main.scale
      XCTAssertGreaterThanOrEqual((item.frame.width * scale).rounded(), 44 * scale)
      XCTAssertGreaterThanOrEqual((item.frame.height * scale).rounded(), 44 * scale)
      XCTAssertTrue(app.frame.contains(item.frame))
    }
    capture("sidebar-largest-type")
    buttons[0].press(forDuration: 0.8)
    XCTAssertTrue(app.buttons["New todo list"].waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["New base"].isHittable)
  }

  /// Third review, item 5: at the largest accessibility size the header stays in its area, above
  /// the tree and below the status bar, and the documentation's name stays readable beside its
  /// Read only badge.
  func testLargestTypeHeaderStaysInItsArea() throws {
    app.launchArguments += ["-UIPreferredContentSizeCategoryName", UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue]
    launch()
    var link = try XCTUnwrap(URLComponents(string: "datalith://open"))
    link.queryItems = [URLQueryItem(name: "vault", value: "Datalith Documentation"), URLQueryItem(name: "path", value: "Welcome.md")]
    XCUIDevice.shared.system.open(try XCTUnwrap(link.url))
    XCTAssertTrue(app.staticTexts["documentTitle"].wait(for: \.label, toEqual: "Welcome", timeout: 10))
    reveal()
    let name = app.staticTexts["Datalith Documentation"]
    XCTAssertTrue(name.waitForExistence(timeout: 5))
    XCTAssertTrue(app.staticTexts["Read only"].exists)
    capture("sidebar-header-largest-type")
    let tree = app.scrollViews["sidebar.tree"]
    let sidebar = app.otherElements["sidebar"]
    // Clear of the status bar, wherever the device puts it (a top strip of its own height; the
    // iPhone Duo's side rail), and above the tree.
    let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    let status = [app.statusBars.firstMatch, springboard.statusBars.firstMatch].first { $0.exists }
    let window = app.windows.firstMatch.frame
    // On the Duo, XCTest reports the status bar over the whole window: no frame to check against.
    let bar = status.map(\.frame).flatMap { $0.contains(window) ? nil : $0 } ?? .zero
    XCTAssertFalse(name.frame.intersects(bar), "the name runs into the status bar \(bar)")
    XCTAssertGreaterThanOrEqual(name.frame.minY, window.minY)
    XCTAssertLessThanOrEqual(name.frame.maxY, tree.frame.minY + 1, "the name covers the tree")
    // Readable: whole words on at most a few lines, not one letter column.
    XCTAssertGreaterThanOrEqual(name.frame.width, sidebar.frame.width * 0.5, "the name is squeezed")
    XCTAssertLessThanOrEqual(name.frame.height, tree.frame.height / 2)
  }

  func testLastTreeRowScrollsAboveNativeToolbar() throws {
    for number in 1...40 {
      try "Row".write(to: vault.appendingPathComponent(String(format: "Row%02d.md", number)), atomically: true, encoding: .utf8)
    }
    launch()
    let bar = app.descendants(matching: .any)["sidebar.toolbar"]
    let last = app.buttons["Row40.md"]
    let scroll = app.scrollViews["sidebar.tree"]
    for _ in 0..<12 {
      if last.exists && last.isHittable && last.frame.maxY <= bar.frame.minY { break }
      scroll.swipeUp()
    }
    XCTAssertTrue(last.isHittable)
    XCTAssertLessThanOrEqual(last.frame.maxY, bar.frame.minY)
    last.tap()
    XCTAssertEqual(app.staticTexts["documentTitle"].label, "Row40")
  }

  func testNewFolderUsesVaultRootWithoutAnOpenFile() throws {
    app.launchArguments = ["-DatalithVault", vault.path]
    app.launch()
    reveal()
    XCTAssertFalse(app.buttons["file.rename"].isEnabled)
    app.buttons["file.new_folder"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 5))
    name.typeText("Inventory\n")
    XCTAssertTrue(name.waitForNonExistence(timeout: 5))
    let folder = vault.appendingPathComponent("Inventory")
    XCTAssertEqual(try folder.resourceValues(forKeys: [.isDirectoryKey]).isDirectory, true)
  }

  func testPadRotationKeepsEditorAndInsertionPoint() throws {
    try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad)
    XCUIDevice.shared.orientation = .portrait
    defer { XCUIDevice.shared.orientation = .portrait }
    launch()
    let toggle = app.buttons["sidebar.toggle"]
    XCTAssertTrue(toggle.exists)
    let reader = app.textViews["note.reading"]
    reader.swipeRight()
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
    capture("ipad-portrait")

    app.buttons["note.edit"].tap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeText("AB")
    XCTAssertEqual(editor.value as? String, "ABOriginal")
    XCUIDevice.shared.orientation = .landscapeLeft
    editor.typeText("X")
    XCTAssertEqual(editor.value as? String, "ABXOriginal")
    app.buttons["editor.done"].tap()
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    capture("ipad-landscape")
  }

  func testPadPointerHighlightsRowAndToolbarAction() throws {
    try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad)
    XCUIDevice.shared.orientation = .portrait
    launch()
    app.buttons["content.share"].hover()
    try XCTSkipUnless(!GCMouse.mice().isEmpty, "iPadOS reports no connected pointer.")
    let row = app.buttons["Ref.md"]
    let action = app.buttons["settings.open"]
    let rowBefore = row.screenshot()
    row.hover()
    XCTAssertNotEqual(row.screenshot().pngRepresentation, rowBefore.pngRepresentation)
    capture("ipad-hover-row")
    let actionBefore = action.screenshot()
    action.hover()
    XCTAssertNotEqual(action.screenshot().pngRepresentation, actionBefore.pngRepresentation)
    capture("ipad-hover-settings")
    XCTAssertTrue(app.textViews["note.reading"].exists)
  }

  private func capture(_ name: String) {
    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = name
    capture.lifetime = .keepAlways
    add(capture)
  }

  func testDocumentationDisablesWriteActions() {
    launch()
    app.buttons["vault.switch"].tap()
    // The recent vaults come first; earlier tests leave many.
    let documentation = app.buttons["vault.documentation"]
    for _ in 0..<6 where !documentation.isHittable { app.collectionViews.firstMatch.swipeUp() }
    documentation.tap()
    // The documentation opens on its welcome note, which closes the drawer (the core's rule).
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    let rename = app.buttons["file.rename"]
    XCTAssertTrue(rename.waitForExistence(timeout: 5))
    for id in ["file.new_note", "file.new_folder", "file.rename"] {
      XCTAssertFalse(app.buttons[id].isEnabled)
    }
    app.buttons["file.new_note"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.8)
    XCTAssertFalse(app.buttons["New todo list"].exists)
    XCTAssertTrue(app.descendants(matching: .any)["sidebar.toolbar"].buttons["settings.open"].isEnabled)
    app.buttons["Basics.md"].tap()
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    XCTAssertFalse(app.buttons["note.edit"].exists)
    reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 40, dy: 32)).doubleTap()
    XCTAssertTrue(reader.exists)
    XCTAssertFalse(app.textViews["noteEditor"].exists)
  }

  func testLandscapeShareBarAfterClosingSidebar() throws {
    let original = XCUIDevice.shared.orientation
    XCUIDevice.shared.orientation = .landscapeLeft
    defer { XCUIDevice.shared.orientation = original }
    app.launchArguments += ["-theme.appearance", "light", "-theme.light", "Solarized Light"]
    launch()
    let toggle = app.buttons["sidebar.toggle"]
    if toggle.exists { toggle.tap() }
    else { app.buttons["closeSidebar"].tap() }

    let share = app.buttons["content.share"]
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(share.isHittable)
    if share.frame.maxX <= reader.frame.minX || share.frame.minX >= reader.frame.maxX {
      // On the Duo the system can place Share in a side rail. A hidden drawer
      // used to paint over the rail even though XCTest considered Share hittable.
      func backgroundPixel(_ element: XCUIElement) throws -> Data {
        let image = try XCTUnwrap(element.screenshot().image.cgImage)
        let area = CGRect(x: image.width / 8, y: image.height * 7 / 8, width: 1, height: 1)
        let pixel = try XCTUnwrap(image.cropping(to: area))
        return try XCTUnwrap(UIImage(cgImage: pixel).pngData())
      }
      XCTAssertEqual(try backgroundPixel(share), try backgroundPixel(reader))
    }
    share.tap()
    XCTAssertTrue(app.collectionViews["activityCollectionView"].waitForExistence(timeout: 5))
  }
}
