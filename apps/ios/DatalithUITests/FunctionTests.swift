import XCTest

final class FunctionTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launch()
    }

    func testOpenDocumentation() {
        let open = app.buttons["openDocumentation"]
        XCTAssertTrue(open.waitForExistence(timeout: 10))
        keep("before")
        open.tap()
        XCTAssertTrue(app.buttons["fileTitle"].firstMatch.waitForExistence(timeout: 10))
        XCTAssertFalse(app.navigationBars["Datalith Documentation"].exists)
        XCTAssertFalse(app.buttons["Edit"].exists)
        let welcome = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "You are reading")).firstMatch
        XCTAssertTrue(welcome.waitForExistence(timeout: 10))
        keep("after")
        let title = app.buttons["fileTitle"].firstMatch
        XCTAssertEqual(title.label, "Welcome")
        title.tap()
        XCTAssertTrue(app.buttons["Find in note"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Copy path"].firstMatch.isEnabled)
        XCTAssertFalse(app.buttons["Rename"].firstMatch.isEnabled)
    }

    private func keep(_ name: String) {
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = name
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }
}
