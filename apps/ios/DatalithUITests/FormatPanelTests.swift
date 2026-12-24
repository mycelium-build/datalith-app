#if targetEnvironment(simulator)
import XCTest

final class FormatPanelTests: XCTestCase {
  func testHeadingAndUndoWithPanelOpen() throws {
    continueAfterFailure = false
    let app = XCUIApplication()
    let id = UUID().uuidString
    let root = URL.temporaryDirectory.appending(path: id, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer {
      app.terminate()
      try? FileManager.default.removeItem(at: root)
    }
    let source = "Bord de mer\n\nDépart à vélo près du port.\n"
    try Data(source.utf8).write(to: root.appending(path: "Voyage.md"))
    let recent = ["id": id, "name": id, "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = [
      "-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, "Voyage.md", "-showFiles", "NO",
    ]
    app.launch()

    func capture(_ name: String) {
      let shot = XCTAttachment(screenshot: app.screenshot())
      shot.name = name
      shot.lifetime = .keepAlways
      add(shot)
    }

    let edit = app.buttons["Edit"].firstMatch
    XCTAssertTrue(edit.waitForExistence(timeout: 20))
    edit.tap()
    let format = app.buttons["Format"].firstMatch
    XCTAssertTrue(format.waitForExistence(timeout: 10))
    capture("Keyboard")
    format.tap()
    let heading = app.buttons["Heading 2"].firstMatch
    XCTAssertTrue(heading.waitForExistence(timeout: 5))
    capture("Panel")
    heading.tap()
    let body = app.textViews.firstMatch
    XCTAssertEqual(body.value as? String, "## " + source)
    capture("Heading")
    app.buttons["Undo"].firstMatch.tap()
    XCTAssertEqual(body.value as? String, source)
    app.buttons["Show keyboard"].firstMatch.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
  }
}
#endif
