import XCTest

@MainActor
final class VaultRemovalTests: XCTestCase {
  func testCancelStalePickerThenRemoveStaleAndActiveInSameSheet() throws {
    continueAfterFailure = false
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let app = XCUIApplication()
    let names = ["Fallback", "Stale", "Active"].map {
      $0 + "-" + String(UUID().uuidString.prefix(4))
    }
    addTeardownBlock { @MainActor in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    for name in names {
      let url = root.appendingPathComponent(name)
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
      app.launchArguments = ["-DatalithVault", url.path]
      app.launch()
      XCTAssertTrue(app.buttons["vaultMenu"].waitForExistence(timeout: 10))
      XCTAssertTrue(app.buttons["vaultMenu"].label.contains(name))
    }
    try FileManager.default.removeItem(at: root.appendingPathComponent(names[1]))
    app.buttons["vaultMenu"].tap()
    let stale = app.buttons[names[1]]
    XCTAssertTrue(stale.waitForExistence(timeout: 5))
    stale.tap()
    let picker = app.buttons["DOCPicker.actionButton"]
    XCTAssertTrue(picker.waitForExistence(timeout: 8))
    if app.frame.width >= 700 {
      // The regular-width Files picker has its close control in the leading
      // sidebar, outside the remote browsing view's accessibility hierarchy.
      app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 32, dy: 64)).tap()
    } else {
      let browser = app.otherElements["Browse View (Picker)"]
      let grip = browser.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.01))
      grip.press(
        forDuration: 0.1,
        thenDragTo: browser.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.92)))
    }
    XCTAssertTrue(picker.waitForNonExistence(timeout: 5))
    func removeRecent(_ name: String) {
      let row = app.buttons[name]
      XCTAssertTrue(row.waitForExistence(timeout: 5))
      let start = row.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
      start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: -105, dy: 0)))
      let remove = app.buttons["Remove"].firstMatch
      XCTAssertTrue(remove.waitForExistence(timeout: 3))
      remove.tap()
      XCTAssertTrue(row.waitForNonExistence(timeout: 5))
    }
    removeRecent(names[1])
    removeRecent(names[2])
    XCTAssertEqual(app.state, .runningForeground)
    XCTAssertTrue(app.buttons[names[0]].isSelected)
    let proof = XCTAttachment(screenshot: app.screenshot())
    proof.name = "Fallback selected after both removals"
    proof.lifetime = .keepAlways
    add(proof)
    removeRecent(names[0])
  }
}
