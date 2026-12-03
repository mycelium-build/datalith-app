import UIKit
import XCTest

/// A note in reading on the core (spec §5.13, S2I): one tap follows a link, toggles a checkbox or
/// shows an image; two taps edit at the caret; a long press on a link opens the core's link sheet,
/// anywhere else it selects. Android's NoteReaderTest walks the same steps.
@MainActor
final class NoteReaderTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!
  private let note = """
    # Reader

    Plain words, then [[Other|a link]].

    - [ ] First task

    ![Deep work](cover.png)
    """

  override func setUpWithError() throws {
    continueAfterFailure = false
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    try note.write(to: file("Reader.md"), atomically: true, encoding: .utf8)
    try "# Other".write(to: file("Other.md"), atomically: true, encoding: .utf8)
    let cover = UIGraphicsImageRenderer(size: CGSize(width: 120, height: 80)).image { context in
      UIColor.systemTeal.setFill()
      context.fill(CGRect(x: 0, y: 0, width: 120, height: 80))
    }
    try XCTUnwrap(cover.pngData()).write(to: file("cover.png"))
  }

  override func tearDownWithError() throws {
    app.terminate()
    if let vault { try FileManager.default.removeItem(at: vault) }
  }

  private func file(_ name: String) -> URL { vault.appendingPathComponent(name) }

  private func open(_ document: String = "Reader.md") -> XCUIElement {
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", document, "-defaultOpenMode", "reading",
    ]
    app.launch()
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(reader.waitForExistence(timeout: 10))
    return reader
  }

  private var title: XCUIElement { app.staticTexts["documentTitle"] }

  private func source() throws -> String { try String(contentsOf: file("Reader.md"), encoding: .utf8) }

  func testOneTapFollowsALinkAndBackReturns() throws {
    let reader = open()
    let link = reader.links["a link"]
    XCTAssertTrue(link.waitForExistence(timeout: 5))
    link.tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Other", timeout: 5))
    let back = app.buttons["nav.back"]
    XCTAssertTrue(back.isEnabled)
    back.tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Reader", timeout: 5))
    XCTAssertTrue(app.buttons["nav.forward"].isEnabled)
  }

  /// The checkbox toggle in reading, the gap S2I closes on iOS.
  func testACheckboxTogglesItsTaskInTheFile() throws {
    let reader = open()
    let box = reader.descendants(matching: .any)["First task"].firstMatch
    XCTAssertTrue(box.waitForExistence(timeout: 5))
    box.tap()
    let checked = expectation(for: NSPredicate { _, _ in
      (try? self.source())?.contains("- [x] First task") == true
    }, evaluatedWith: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [checked], timeout: 5), .completed)
    // Still reading: one tap never edits.
    XCTAssertTrue(reader.exists)
    XCTAssertFalse(app.textViews["noteEditor"].exists)
  }

  func testTwoTapsEditAtTheCaretAndDoneReads() throws {
    let reader = open()
    let link = reader.links["a link"]
    XCTAssertTrue(link.waitForExistence(timeout: 5))
    // On "then", just before the link.
    link.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: -12, dy: 0))
      .doubleTap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    XCTAssertTrue(app.otherElements["note.editing"].exists)
    editor.typeText("Z")
    app.buttons["editor.done"].tap()
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
    let text = try source()
    let z = try XCTUnwrap(text.range(of: "Z"))
    XCTAssertGreaterThan(z.lowerBound, try XCTUnwrap(text.range(of: "Plain")).upperBound, text)
    XCTAssertLessThan(z.lowerBound, try XCTUnwrap(text.range(of: "[[Other")).lowerBound, text)
  }

  func testALongPressOnALinkOffersOpenAndCopyLink() throws {
    let reader = open()
    let link = reader.links["a link"]
    XCTAssertTrue(link.waitForExistence(timeout: 5))
    link.press(forDuration: 1.0)
    let sheet = app.descendants(matching: .any)["sheet.link_actions"]
    XCTAssertTrue(sheet.waitForExistence(timeout: 5))
    XCTAssertEqual(sheet.buttons["link.open"].label, "Open")
    XCTAssertEqual(sheet.buttons["link.copy"].label, "Copy link")
    sheet.buttons["link.open"].tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Other", timeout: 5))
  }

  /// Anywhere else a long press is the text's: it selects and offers Copy, and no sheet opens.
  func testALongPressOnTextSelects() throws {
    let reader = open()
    let link = reader.links["a link"]
    XCTAssertTrue(link.waitForExistence(timeout: 5))
    link.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: -80, dy: 0))
      .press(forDuration: 1.0)
    let copy = app.menuItems["Copy"].exists ? app.menuItems["Copy"] : app.buttons["Copy"]
    XCTAssertTrue(copy.waitForExistence(timeout: 5))
    XCTAssertFalse(app.descendants(matching: .any)["sheet.link_actions"].exists)
  }

  func testATappedImageShowsItAndBackReturns() throws {
    let reader = open()
    let image = reader.descendants(matching: .any)["Deep work"].firstMatch
    XCTAssertTrue(image.waitForExistence(timeout: 5))
    image.tap()
    XCTAssertTrue(app.otherElements["image"].waitForExistence(timeout: 5))
    XCTAssertTrue(title.wait(for: \.label, toEqual: "cover", timeout: 5))
    app.buttons["nav.back"].tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Reader", timeout: 5))
  }

  /// S2 review, bug 3: an image inside a paragraph of text is drawn where it sits, and one tap
  /// shows it.
  func testAnImageInsideTextIsDrawnAndATapShowsIt() throws {
    try "Cover: ![](cover.png) and more words.\n".write(
      to: file("Inline.md"), atomically: true, encoding: .utf8)
    let reader = open("Inline.md")
    let image = reader.descendants(matching: .any)["cover.png"].firstMatch
    XCTAssertTrue(image.waitForExistence(timeout: 5))
    // Drawn as the picture (80 points tall), not as its name.
    let drawn = expectation(for: NSPredicate { _, _ in image.frame.height > 60 }, evaluatedWith: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [drawn], timeout: 5), .completed, "\(image.frame)")
    image.tap()
    XCTAssertTrue(app.otherElements["image"].waitForExistence(timeout: 5))
    XCTAssertTrue(title.wait(for: \.label, toEqual: "cover", timeout: 5))
  }

  /// S2 review, bug 8: front matter that cannot be read is shown as written, as code, under the
  /// error.
  func testUnreadableFrontMatterIsShownAsWritten() throws {
    try "---\nd:\n 1. a\n 1. b\nloose text\n---\nBody\n".write(
      to: file("Broken.md"), atomically: true, encoding: .utf8)
    _ = open("Broken.md")
    let source = app.descendants(matching: .any)["reader.properties.source"].firstMatch
    XCTAssertTrue(source.waitForExistence(timeout: 5))
    let written = app.descendants(matching: .any)
      .matching(NSPredicate(format: "label CONTAINS %@", "loose text")).firstMatch
    XCTAssertTrue(written.exists)
    let error = app.descendants(matching: .any)
      .matching(NSPredicate(format: "label BEGINSWITH %@", "Invalid YAML frontmatter")).firstMatch
    XCTAssertTrue(error.exists)
  }

  /// S2I review, blocker: a table whose header has a blank cell (`| | Planned | Actual |`) is
  /// drawn with that cell kept; reading it used to crash.
  func testATableWithABlankHeaderCellIsDrawn() throws {
    try "# Week\n\n| | Planned | Actual |\n|---|---|---|\n| Mon | 3 | 4 |\n".write(
      to: file("Week.md"), atomically: true, encoding: .utf8)
    _ = open("Week.md")
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Week", timeout: 5))
    XCTAssertEqual(app.state, .runningForeground)
    XCTAssertTrue(app.textViews["note.reading"].exists)
  }

  /// S2I review, blocker: a `mailto:` link goes to the system, which picks the app that sends
  /// mail; the in-app browser (web pages only) used to crash on it.
  func testAMailtoLinkGoesToTheSystem() throws {
    try "# Contact\n\n[Email Alice](mailto:alice@example.com)\n".write(
      to: file("Contact.md"), atomically: true, encoding: .utf8)
    let reader = open("Contact.md")
    let link = reader.links["Email Alice"]
    XCTAssertTrue(link.waitForExistence(timeout: 5))
    link.tap()
    // No in-app browser; the app is still running (in front, or behind the mail app).
    Thread.sleep(forTimeInterval: 2)
    XCTAssertNotEqual(app.state, .notRunning)
    XCTAssertFalse(app.otherElements["SFSafariView"].exists)
    if app.state == .runningForeground {
      XCTAssertTrue(title.wait(for: \.label, toEqual: "Contact", timeout: 5))
    }
  }

  /// S2I review: an image that is no file of the vault shows the target its author wrote, in a
  /// muted placeholder, instead of disappearing.
  func testAMissingImageShowsItsTarget() throws {
    try "# Gone\n\n![](gone.png)\n".write(to: file("Gone.md"), atomically: true, encoding: .utf8)
    let reader = open("Gone.md")
    let shown = reader.descendants(matching: .any)
      .matching(NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", "gone.png", "gone.png"))
      .firstMatch
    XCTAssertTrue(shown.waitForExistence(timeout: 5))
  }
}
