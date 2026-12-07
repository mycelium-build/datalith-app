import XCTest

extension XCUIApplication {
  /// The drawer's swipe, over the content. On an iPhone Duo, whose screen is two panels, XCTest's
  /// swipe on the application element (or a drag from its coordinates) never reaches the app; a
  /// swipe on one of its elements does. The note, else the document's title, else the window.
  @MainActor func swipeOpenDrawer() {
    let targets = [textViews["note.reading"], staticTexts["documentTitle"], windows.firstMatch]
    (targets.first { $0.exists && $0.isHittable } ?? windows.firstMatch).swipeRight()
  }
}
