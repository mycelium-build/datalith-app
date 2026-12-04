import XCTest

@MainActor
final class DocumentReselectionTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!
  private let library = "examples/bases/Library.base"

  override func setUpWithError() throws {
    continueAfterFailure = false
    let sample = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "vault", withExtension: nil))
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.copyItem(at: sample, to: vault)
  }

  override func tearDownWithError() throws {
    app.terminate()
    if let vault { try FileManager.default.removeItem(at: vault) }
  }

  private func launch(_ path: String, arguments: [String] = []) {
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", path,
                           "-defaultOpenMode", "reading"] + arguments
    app.launch()
  }

  private func reselect(_ path: String, visible: XCUIElement) {
    XCTAssertTrue(visible.waitForExistence(timeout: 8))
    let row = app.buttons[path]
    if !row.exists || !row.isHittable {
      // A graph node owns a drag that begins on it. Start on the document header.
      let header = app.staticTexts["documentTitle"].frame
      let start = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: 20, dy: header.midY))
      start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: app.frame.width * 0.7, dy: 0)))
    }
    // The core keeps folders as the user left them: open those above a deep file.
    let parts = path.split(separator: "/").map(String.init)
    for depth in 1..<parts.count {
      let folder = parts[..<depth].joined(separator: "/")
      let child = parts[...depth].joined(separator: "/")
      if app.buttons[folder].waitForExistence(timeout: 4), !app.buttons[child].exists {
        app.buttons[folder].tap()
      }
    }
    XCTAssertTrue(row.wait(for: \.isHittable, toEqual: true, timeout: 4))
    XCTAssertTrue(row.isSelected)
    row.tap()
    XCTAssertTrue(visible.waitForExistence(timeout: 8), path)
    XCTAssertFalse(app.staticTexts["Loading Base…"].exists)
  }

  func testReselectLibraryInEachLayoutAndOverviewGraph() {
    launch(library)
    let picker = app.staticTexts["base.view"]
    for layout in ["Library by status", "Recently touched", "Covers", "Reading board"] {
      XCTAssertTrue(picker.waitForExistence(timeout: 8))
      if picker.label != layout {
        app.buttons["base.views"].tap()
        app.buttons[layout].tap()
      }
      let content = layout == "Reading board" ? app.buttons["kanban.new_card"]
        : app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", layout == "Recently touched" ? "Thinking in Systems" : "Slow Productivity")).firstMatch
      reselect(library, visible: content)
      XCTAssertEqual(picker.label, layout)
      capture("reselected-" + layout)
    }
    app.terminate()
    launch("Overview.base")
    reselect("Overview.base", visible: app.buttons["graph.find"])
    XCTAssertEqual(picker.label, "Wiki")
    capture("reselected-Overview")
  }

  func testReselectNoteTodoAndImage() throws {
    for (path, view) in [
      ("Basics.md", app.textViews["note.reading"]),
      ("Tour.todotxt", app.buttons["todo.row.0"]),
      ("examples/bases/notes/covers/thinking-in-systems.png", app.descendants(matching: .any)["imageViewer"]),
    ] {
      launch(path)
      reselect(path, visible: view)
      app.terminate()
    }
  }

  func testFindInOverviewAtDefaultAndAccessibilitySizes() {
    let name = UIDevice.current.userInterfaceIdiom == .pad ? "Clipper" : "Basics"
    for size in [UIContentSizeCategory.large, .accessibilityExtraExtraExtraLarge] {
      for appearance in ["light", "dark"] {
        launch("Overview.base", arguments: [
          "-UIPreferredContentSizeCategoryName", size.rawValue, "-theme.appearance", appearance,
          "-theme." + appearance, "Datalith " + appearance.capitalized,
        ])
        let fit = app.buttons["graph.fit"]
        XCTAssertTrue(fit.waitForExistence(timeout: 10))
        fit.tap()
        app.buttons["graph.find"].tap()
        app.textFields["graph.query"].typeText(name)
        app.buttons["graph.result." + name + ".md"].tap()
        let node = app.buttons["graph.node." + name + ".md"]
        let canvas = app.descendants(matching: .any)["graph.canvas"].firstMatch.frame
        let centered = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
          node.isSelected && abs(node.frame.midX - canvas.midX) < 2 && abs(node.frame.midY - canvas.midY) < 2
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [centered], timeout: 5), .completed)
        capture("find-" + (size == .large ? "default-" : "ax5-") + appearance)
        app.terminate()
      }
    }
  }

  private func capture(_ name: String) {
    let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
    attachment.name = name
    attachment.lifetime = .keepAlways
    add(attachment)
  }
}
