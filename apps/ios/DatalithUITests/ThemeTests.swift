#if targetEnvironment(simulator)
import XCTest

final class ThemeTests: XCTestCase {
  private let app = XCUIApplication()
  private let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  private var previous: String?
  private var dark = false

  override func setUpWithError() throws {
    continueAfterFailure = false
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    let id = root.lastPathComponent
    let recent = ["id": id, "name": "Trips", "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id]
  }

  private func launch(_ file: String) {
    let args = app.launchArguments
    app.launchArguments += ["-lastFile:" + root.lastPathComponent, file,
                            "-showFiles", file == "absent" ? "YES" : "NO"]
    app.launch()
    app.launchArguments = args
  }

  private func button(_ name: String) -> XCUIElement {
    let button = app.buttons[name].firstMatch
    XCTAssertTrue(button.waitForExistence(timeout: 15), name)
    return button
  }

  private func gallery() {
    launch("absent")
    button("Settings").tap()
    button("themes").tap()
  }

  override func tearDownWithError() throws {
    defer {
      app.terminate()
      try? FileManager.default.removeItem(at: root)
    }
    if let previous {
      gallery()
      button(previous).tap()
    }
  }

  private func check(_ name: String, inset: Bool = false, bar: Bool = false, danger: Bool = false) throws {
    let screenshot = app.screenshot()
    let attachment = XCTAttachment(screenshot: screenshot)
    attachment.name = name
    attachment.lifetime = .keepAlways
    add(attachment)
    let image = try XCTUnwrap(screenshot.image.cgImage)
    let side = 160
    var rgba = [UInt8](repeating: 0, count: side * side * 4)
    try rgba.withUnsafeMutableBytes { bytes in
      let context = try XCTUnwrap(CGContext(data: bytes.baseAddress, width: side, height: side,
        bitsPerComponent: 8, bytesPerRow: side * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
      context.interpolationQuality = .none
      context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
    }
    func matches(_ rgb: Int) -> Int {
      stride(from: 0, to: rgba.count, by: 4).filter { offset in
        (0..<3).allSatisfy { i in
          abs(Int(rgba[offset + i]) - ((rgb >> (16 - 8 * i)) & 255)) <= 2
        }
      }.count
    }
    // Solarized's document, recessed and bar surfaces must reach the rendered pixels.
    XCTAssertGreaterThan(matches(dark ? 0x002b36 : 0xfdf6e3), 500, name)
    if inset { XCTAssertGreaterThan(matches(dark ? 0x073642 : 0xeee8d5), 100, name) }
    if danger { XCTAssertGreaterThan(matches(dark ? 0x7d2f0d : 0x755858), 3, name) }
    if bar { XCTAssertGreaterThan(matches(dark ? 0x09323d : 0xf4ecd7), 100, name) }
  }

  func testAppearanceSurvivesRelaunchIndependentlyOfGallery() throws {
    func settings() {
      launch("absent")
      button("Settings").tap()
      _ = button("System")
    }
    settings()
    let modes = ["System", "Light", "Dark"]
    let original = try XCTUnwrap(modes.first { button($0).isSelected })
    defer {
      settings()
      button(original).tap()
    }
    for mode in ["Dark", "Light", "System"] {
      button(mode).tap()
      XCTAssertTrue(button(mode).isSelected)
      button("themes").tap()
      let active = button("Dark").isSelected ? "Dark" : "Light"
      if mode != "System" { XCTAssertEqual(active, mode) }
      button(active == "Light" ? "Dark" : "Light").tap()
      settings()
      XCTAssertTrue(button(mode).isSelected)
      button("themes").tap()
      XCTAssertTrue(button(active).isSelected)
      settings()
    }
  }

  func testThemeSurvivesRelaunchAcrossDocuments() throws {
    let note = """
      ---
      status: Ready
      ---
      A river walk.

      ```
      river()
      ```

      | City | Distance |
      | --- | --- |
      | Paris | 4 km |
      """
    try Data(note.utf8).write(to: root.appending(path: "Atlas.md"))
    try Data("Pack maps".utf8).write(to: root.appending(path: "Packing.todotxt"))
    let views = """
      filters: 'file.ext == "md"'
      views:
        - {type: table, name: Library, order: [file.name]}
        - {type: kanban, name: Trips, groupBy: {property: status}, order: [file.name]}
        - {type: graph, name: Map}
      """
    try Data(views.utf8).write(to: root.appending(path: "Projects.base"))
    gallery()
    dark = button("Dark").isSelected
    let selected = app.buttons.matching(NSPredicate(format: "selected == true")).allElementsBoundByIndex
    previous = try XCTUnwrap(selected.first { !["Light", "Dark"].contains($0.label) }).label
    button(dark ? "Solarized Dark" : "Solarized Light").tap()

    launch("Atlas.md")
    XCTAssertTrue(app.staticTexts["Paris"].firstMatch.waitForExistence(timeout: 15))
    try check("Note, code and table", inset: true)
    button("Search").tap()
    let field = app.textFields["Search"].firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 10))
    field.typeText("river")
    _ = button("text:Atlas.md")
    try check("Search")
    button("Cancel").tap()
    button("Edit").tap()
    button("Format").tap()
    _ = button("Heading 2")
    try check("Editor and formatting panel", bar: true)

    launch("Packing.todotxt")
    let task = app.staticTexts["Pack maps"].firstMatch
    XCTAssertTrue(task.waitForExistence(timeout: 15))
    try check("Tasks")
    task.tap()
    _ = button("Delete")
    try check("Task sheet", danger: true)

    launch("Projects.base")
    _ = button("Library")
    try check("Base")
    button("Library").tap()
    button("Trips").tap()
    _ = button("Atlas")
    try check("Kanban")
    button("Trips").tap()
    button("Map").tap()
    _ = button("Fit graph")
    try check("Graph")
  }
}
#endif
