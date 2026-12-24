#if targetEnvironment(simulator)
import XCTest

final class FinishingTests: XCTestCase {
  let app = XCUIApplication()
  let vaultID = UUID().uuidString
  var root: URL { URL.temporaryDirectory.appending(path: vaultID, directoryHint: .isDirectory) }

  func launch(file: String = "Atlas.md", source: String = "A short walk") throws {
    continueAfterFailure = false
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    addTeardownBlock { [root, app] in
      app.terminate()
      try FileManager.default.removeItem(at: root)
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

  func testEmptyDocument() throws {
    try launch(file: "absent")
    let window = app.windows.firstMatch
    let start = window.coordinate(withNormalizedOffset: .init(dx: 0.9, dy: 0.4))
    XCTAssertTrue(app.staticTexts["Files"].firstMatch.waitForExistence(timeout: 10)
      || app.staticTexts["Start writing"].firstMatch.exists)
    if !app.staticTexts["Start writing"].firstMatch.isHittable { start.tap() }
    XCTAssertTrue(app.staticTexts["Start writing"].firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["Search"].firstMatch.exists)
    XCTAssertFalse(app.buttons["Edit"].firstMatch.exists)
    keep("empty-document")
  }
}
#endif
