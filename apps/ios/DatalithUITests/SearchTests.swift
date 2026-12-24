#if targetEnvironment(simulator)
import XCTest

final class SearchTests: XCTestCase {
  private let app = XCUIApplication()
  private var field: XCUIElement { app.textFields["Search"].firstMatch }

  private func openSearch() throws {
    continueAfterFailure = false
    let id = UUID().uuidString
    let root = URL.temporaryDirectory.appending(path: id, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root.appending(path: "Plans"), withIntermediateDirectories: true)
    addTeardownBlock { [app] in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    for (name, body) in [
      "Home": "Start here.", "Plans/Été": "On holiday.", "My example": "First draft.",
      "Atlas": (1...40).map { "River \($0)\n\n" }.joined() + "Été in **Paris**.",
      "Bridge": "Another Paris walk.", "Parisian": "A journal.",
    ] {
      try Data(body.utf8).write(to: root.appending(path: name + ".md"))
    }
    let recent = ["id": id, "name": "Trips", "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, "Home.md",
                           "-showFiles", "NO"]
    app.launch()
    XCTAssertTrue(app.staticTexts["Start here."].waitForExistence(timeout: 15))
    app.buttons["Search"].firstMatch.tap()
    XCTAssertTrue(field.waitForExistence(timeout: 5))
  }

  func testFirstLetterAndReturn() throws {
    try openSearch()
    let best = app.buttons["name:Plans/Été.md"]
    XCTAssertFalse(best.exists)
    field.typeText("e")
    XCTAssertTrue(best.waitForExistence(timeout: 5))
    XCTAssertTrue(best.label.contains("Plans"))
    XCTAssertGreaterThan(best.frame.midY, app.buttons["name:My example.md"].frame.midY)
    XCTAssertLessThan(best.frame.midY, field.frame.minY)
    XCTAssertFalse(app.buttons["text:Atlas.md"].exists)
    field.typeText("\n")
    XCTAssertTrue(app.staticTexts["On holiday."].waitForExistence(timeout: 5))
  }

  func testExcerptsAfterNamesFromThirdLetter() throws {
    try openSearch()
    let hit = app.buttons["text:Atlas.md"]
    field.typeText("pa")
    XCTAssertTrue(app.buttons["name:Parisian.md"].waitForExistence(timeout: 5))
    XCTAssertFalse(hit.exists)
    field.typeText("r")
    XCTAssertTrue(hit.waitForExistence(timeout: 10))
    XCTAssertTrue(hit.label.contains("Paris"))
    XCTAssertLessThan(hit.frame.midY, app.buttons["name:Parisian.md"].frame.midY)
  }

  func testChooseTwoPassagesWithoutLosingSearch() throws {
    try openSearch()
    field.typeText("paris")
    let atlas = app.buttons["text:Atlas.md"]
    let bridge = app.buttons["text:Bridge.md"]
    XCTAssertTrue(atlas.waitForExistence(timeout: 10))
    let alongside = field.frame.maxX < app.windows.firstMatch.frame.midX
    let query = field.value as? String
    atlas.tap()
    let paragraph = app.staticTexts["Été in Paris."].firstMatch
    XCTAssertTrue(paragraph.waitForExistence(timeout: 5))
    XCTAssertTrue(paragraph.isHittable)
    if alongside {
      XCTAssertTrue(field.exists)
      XCTAssertLessThan(field.frame.maxX, paragraph.frame.minX)
    } else {
      XCTAssertTrue(field.waitForNonExistence(timeout: 5))
      app.buttons["Search"].firstMatch.tap()
    }
    XCTAssertTrue(bridge.waitForExistence(timeout: 5))
    XCTAssertEqual(field.value as? String, query)
    bridge.tap()
    XCTAssertTrue(app.staticTexts["Another Paris walk."].waitForExistence(timeout: 5))
    if alongside {
      XCTAssertTrue(atlas.isHittable)
      app.buttons["Cancel"].firstMatch.tap()
      XCTAssertTrue(field.waitForNonExistence(timeout: 5))
    }
  }
}
#endif
