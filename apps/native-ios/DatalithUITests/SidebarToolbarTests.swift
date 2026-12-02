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
    if !app.buttons["settings"].isHittable { app.swipeRight() }
    XCTAssertTrue(app.buttons["settings"].waitForExistence(timeout: 4))
  }

  private func launch() {
    app.launch()
    XCTAssertTrue(app.textViews["noteReader"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.buttons["document.share"].isHittable)
    reveal()
  }

  func testCreateInSelectedFolderThenRenameAndRewriteLink() throws {
    launch()
    app.buttons["rename"].tap()
    let name = app.textFields["entryName"]
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Renamed\n")
    XCTAssertTrue(name.waitForNonExistence(timeout: 5))
    XCTAssertTrue(FileManager.default.fileExists(atPath: vault.appendingPathComponent("Work/Renamed.md").path))
    XCTAssertTrue(try String(contentsOf: vault.appendingPathComponent("Ref.md"), encoding: .utf8).contains("Renamed"))
    reveal()
    app.buttons["sidebarNewNote"].tap()
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Child\n")
    XCTAssertTrue(app.textViews["noteEditor"].waitForExistence(timeout: 5))
    XCTAssertTrue(FileManager.default.fileExists(atPath: vault.appendingPathComponent("Work/Child.md").path))
  }

  func testLargestTypeToolbarAndLongPress() {
    app.launchArguments += ["-UIPreferredContentSizeCategoryName", UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue]
    launch()
    let buttons = ["sidebarNewNote", "newFolder", "rename", "settings"].map { app.buttons[$0] }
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

  func testLastTreeRowScrollsAboveNativeToolbar() throws {
    for number in 1...40 {
      try "Row".write(to: vault.appendingPathComponent(String(format: "Row%02d.md", number)), atomically: true, encoding: .utf8)
    }
    launch()
    let bar = app.toolbars["sidebarToolbar"]
    let last = app.buttons["tree.Row40.md"]
    let scroll = app.scrollViews["sidebarTree"]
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
    XCTAssertFalse(app.buttons["rename"].isEnabled)
    app.buttons["newFolder"].tap()
    let name = app.textFields["entryName"]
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
    let toggle = app.buttons["toggleSidebar"]
    XCTAssertTrue(toggle.exists)
    let reader = app.textViews["noteReader"]
    reader.swipeRight()
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
    capture("ipad-portrait")

    app.buttons["document.toggleEdit"].tap()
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
    app.buttons["document.share"].hover()
    try XCTSkipUnless(!GCMouse.mice().isEmpty, "iPadOS reports no connected pointer.")
    let row = app.buttons["tree.Ref.md"]
    let action = app.buttons["settings"]
    let rowBefore = row.screenshot()
    row.hover()
    XCTAssertNotEqual(row.screenshot().pngRepresentation, rowBefore.pngRepresentation)
    capture("ipad-hover-row")
    let actionBefore = action.screenshot()
    action.hover()
    XCTAssertNotEqual(action.screenshot().pngRepresentation, actionBefore.pngRepresentation)
    capture("ipad-hover-settings")
    XCTAssertTrue(app.textViews["noteReader"].exists)
  }

  private func capture(_ name: String) {
    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = name
    capture.lifetime = .keepAlways
    add(capture)
  }

  func testDocumentationDisablesWriteActions() {
    launch()
    app.buttons["vaultMenu"].tap()
    app.buttons["Datalith Documentation, read only"].tap()
    let rename = app.buttons["rename"]
    XCTAssertTrue(rename.waitForExistence(timeout: 5))
    for id in ["sidebarNewNote", "newFolder", "rename"] {
      XCTAssertFalse(app.buttons[id].isEnabled)
    }
    app.buttons["sidebarNewNote"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.8)
    XCTAssertFalse(app.buttons["New todo list"].exists)
    XCTAssertTrue(app.toolbars["sidebarToolbar"].buttons["settings"].isEnabled)
    app.buttons["tree.Basics.md"].tap()
    let reader = app.textViews["noteReader"]
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    XCTAssertFalse(app.buttons["document.toggleEdit"].exists)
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
    let toggle = app.buttons["toggleSidebar"]
    if toggle.exists { toggle.tap() }
    else { app.buttons["closeSidebar"].tap() }

    let share = app.buttons["document.share"]
    let reader = app.textViews["noteReader"]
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
