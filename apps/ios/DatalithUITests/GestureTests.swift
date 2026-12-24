#if targetEnvironment(simulator)
import XCTest

final class GestureTests: XCTestCase {
  private let app = XCUIApplication()

  private func open(_ file: String = "absent") throws {
    continueAfterFailure = false
    let id = UUID().uuidString
    let root = URL.temporaryDirectory.appending(path: id, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root.appending(path: "Plans"), withIntermediateDirectories: true)
    addTeardownBlock { [app] in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    let walks = (1...80).map { "Walk \($0) along the river." }
    let body = "Map of Paris\n\n" + walks.joined(separator: "\n\n") + "\n\nAnother **map**."
    let tasks = (1...80).map { "Pack item \($0)" }.joined(separator: "\n")
    try Data(tasks.utf8).write(to: root.appending(path: "Packing.todotxt"))
    try Data(body.utf8).write(to: root.appending(path: "Plans/Atlas.md"))
    let recent = ["id": id, "name": "Trips", "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, file,
                           "-showFiles", file == "absent" ? "YES" : "NO"]
    app.launch()
  }

  private func button(_ name: String) -> XCUIElement {
    let item = app.buttons[name].firstMatch
    XCTAssertTrue(item.waitForExistence(timeout: 10), name)
    return item
  }

  private func keep(_ name: String) {
    let image = XCTAttachment(screenshot: app.screenshot())
    image.name = name
    image.lifetime = .keepAlways
    add(image)
  }

  func testHoldCreateForOtherTypes() throws {
    try open()
    button("Create").press(forDuration: 0.8)
    for name in ["New folder", "New todo list", "New base"] {
      XCTAssertTrue(button(name).isEnabled)
    }
    keep("create")
  }

  func testFindInReading() throws {
    try open("Plans/Atlas.md")
    button("fileTitle").tap()
    for name in ["Rename", "Move to…", "Duplicate", "Copy path", "Share", "Delete"] {
      XCTAssertTrue(button(name).isEnabled)
    }
    button("Find in note").tap()
    let field = app.textFields["Find in note"].firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    field.typeText("map")
    XCTAssertTrue(app.staticTexts["1/2"].firstMatch.waitForExistence(timeout: 5))
    button("nextMatch").tap()
    XCTAssertTrue(app.staticTexts["2/2"].firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(app.staticTexts["Another map."].firstMatch.isHittable)
    XCTAssertFalse(app.textViews.firstMatch.exists)
    keep("find")
  }

  private func visibleLine(_ prefix: String) throws -> XCUIElement {
    let labels = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", prefix))
    XCTAssertTrue(labels.firstMatch.waitForExistence(timeout: 10))
    let window = app.windows.firstMatch
    let start = window.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.8))
    let end = window.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.2))
    start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
    let middle = window.frame.midY
    let visible = labels.allElementsBoundByIndex.first {
      $0.frame.midY > 120 && $0.frame.midY < middle && $0.isHittable
    }
    let label = try XCTUnwrap(visible).label
    return app.staticTexts[label].firstMatch
  }

  func testReturnToNoteAndFilteredTasks() throws {
    try open("Plans/Atlas.md")
    let walk = try visibleLine("Walk ")
    let y = walk.frame.minY
    XCTAssertFalse(button("fileTitle").isHittable)
    defer { XCUIDevice.shared.orientation = .portrait }
    XCUIDevice.shared.orientation = .landscapeLeft
    XCTAssertTrue(walk.isHittable)
    XCUIDevice.shared.orientation = .portrait
    XCTAssertEqual(walk.frame.minY, y, accuracy: 3)
    button("Search").tap()
    let search = app.textFields["Search"].firstMatch
    XCTAssertTrue(search.waitForExistence(timeout: 5))
    search.typeText("Packing")
    let result = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Packing'")).firstMatch
    XCTAssertTrue(result.waitForExistence(timeout: 10))
    result.tap()
    button("Filter").tap()
    button("Incomplete").tap()
    let filter = app.staticTexts["Filtered: Incomplete"].firstMatch
    XCTAssertTrue(filter.waitForExistence(timeout: 5))
    let task = try visibleLine("Pack item")
    let taskY = task.frame.minY
    button("Back").tap()
    XCTAssertTrue(walk.waitForExistence(timeout: 10))
    XCTAssertEqual(walk.frame.minY, y, accuracy: 3)
    keep("return")
    button("Forward").tap()
    XCTAssertTrue(task.waitForExistence(timeout: 10))
    XCTAssertTrue(filter.waitForExistence(timeout: 5))
    XCTAssertEqual(task.frame.minY, taskY, accuracy: 3)
  }

  func testFileRowAndCopyPath() throws {
    try open()
    button("Plans").tap()
    let row = button("Atlas")
    XCTAssertEqual(row.frame.height, 44, accuracy: 1)
    row.press(forDuration: 0.8)
    let copy = button("Copy path")
    keep("files")
    copy.tap()
    row.tap()
    button("Search").tap()
    let field = app.textFields["Search"].firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 5))
    field.press(forDuration: 1)
    app.menuItems["Paste"].firstMatch.tap()
    XCTAssertEqual(field.value as? String, "Plans/Atlas.md")
  }
}
#endif
