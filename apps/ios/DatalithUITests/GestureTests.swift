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
    try Data("Map".utf8).write(to: root.appending(path: "Plans/Atlas.md"))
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
