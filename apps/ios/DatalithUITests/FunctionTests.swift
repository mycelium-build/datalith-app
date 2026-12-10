import XCTest

/// One test per function of the core, along the path a person takes. scripts/mobile/prove.sh runs
/// one and keeps its screenshots as evidence.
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
        XCTAssertTrue(app.navigationBars["Datalith Documentation"].waitForExistence(timeout: 10))
        let welcome = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "You are reading")).firstMatch
        XCTAssertTrue(welcome.waitForExistence(timeout: 10))
        keep("after")
    }

    private func keep(_ name: String) {
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = name
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }
}
