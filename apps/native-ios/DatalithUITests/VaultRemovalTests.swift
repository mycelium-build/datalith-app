import XCTest

/// The vault switcher's recent rows (the core's `SheetView.Vaults`): a swipe reveals Remove;
/// removing the open vault falls back to the next recent one.
@MainActor
final class VaultRemovalTests: XCTestCase {
  func testRemoveActiveThenFallbackFromSwipeActions() throws {
    continueAfterFailure = false
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let app = XCUIApplication()
    let names = ["Fallback", "Active"].map { $0 + "-" + String(UUID().uuidString.prefix(4)) }
    addTeardownBlock { @MainActor in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    for name in names {
      let url = root.appendingPathComponent(name)
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
      app.launchArguments = ["-DatalithVault", url.path]
      app.launch()
      // The sidebar names the open vault.
      if !app.staticTexts[name].waitForExistence(timeout: 5) { app.swipeOpenDrawer() }
      XCTAssertTrue(app.staticTexts[name].waitForExistence(timeout: 10))
    }
    app.buttons["vault.switch"].tap()
    func removeRecent(_ name: String) {
      let row = app.buttons.matching(identifier: "sheet.vaults.recent").matching(
        NSPredicate(format: "label == %@", name)
      ).firstMatch
      XCTAssertTrue(row.waitForExistence(timeout: 5))
      let start = row.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
      start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: -120, dy: 0)))
      let remove = app.buttons["vault.remove"].firstMatch
      XCTAssertTrue(remove.waitForExistence(timeout: 3))
      remove.tap()
      XCTAssertTrue(row.waitForNonExistence(timeout: 5))
    }
    removeRecent(names[1])
    XCTAssertEqual(app.state, .runningForeground)
    // The open vault went: the core opens the next recent one, which closes the switcher.
    if !app.staticTexts[names[0]].waitForExistence(timeout: 5) { app.swipeOpenDrawer() }
    XCTAssertTrue(app.staticTexts[names[0]].waitForExistence(timeout: 5))
    app.buttons["vault.switch"].tap()
    let fallback = app.buttons.matching(identifier: "sheet.vaults.recent").matching(
      NSPredicate(format: "label == %@", names[0])
    ).firstMatch
    XCTAssertTrue(fallback.waitForExistence(timeout: 5))
    XCTAssertTrue(fallback.isSelected)
    let proof = XCTAttachment(screenshot: app.screenshot())
    proof.name = "Fallback selected after removing the open vault"
    proof.lifetime = .keepAlways
    add(proof)
    removeRecent(names[0])
  }
}
