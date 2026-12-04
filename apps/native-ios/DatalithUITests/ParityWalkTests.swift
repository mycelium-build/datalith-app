import XCTest

/// The parity walk (architecture §12.7): every walk state of the manifest, and per surface what the
/// app shows (identifier, label, enabled), written to apps/native-ios/build/parity/ios.json.
@MainActor
final class ParityWalkTests: XCTestCase {
  private struct Step: Decodable {
    struct Entry: Decodable {
      let key: String
      let enabled: Bool
    }
    struct Surface: Decodable {
      let surface: String
      let items: [Entry]
    }
    let key: String
    let screen: String
    let surfaces: [Surface]
    /// The text a walk step has typed in the editor (a wiki link, for the suggestions).
    let typed: String?
  }

  private let app = XCUIApplication()

  private func items(_ surface: String) -> [[String: Any]] {
    let container = app.descendants(matching: .any).matching(identifier: surface).firstMatch
    // A settings page's lists (theme cards, licences) are its content: left out before XCUITest
    // reads each element.
    let entries = NSPredicate(format: "NOT (identifier BEGINSWITH %@) AND NOT (identifier BEGINSWITH %@)",
                              Self.content[0], Self.content[1])
    // A settings page is a list: its cells are unnamed buttons around the rows.
    let rows = surface.hasPrefix("settings.")
      ? NSCompoundPredicate(andPredicateWithSubpredicates: [entries, NSPredicate(format: "identifier != %@", "")])
      : entries
    var buttons = container.exists
      ? container.descendants(matching: .button).matching(rows).allElementsBoundByIndex : []
    if surface == "sheet.vaults.row" {
      // A recent vault's actions are its swipe actions: the buttons its cell reveals.
      let row = app.buttons["sheet.vaults.recent"].firstMatch
      if row.waitForExistence(timeout: 10) {
        // The buttons the swipe reveals in the list: those that were not there before it.
        let list = app.collectionViews.firstMatch.descendants(matching: .button)
        let before = Set(list.allElementsBoundByIndex.map(\.identifier))
        let start = row.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
        start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: -120, dy: 0)))
        _ = list.element(boundBy: before.count).waitForExistence(timeout: 3)
        buttons = list.allElementsBoundByIndex.filter { !before.contains($0.identifier) }
      }
    }
    // The keyboard bar's suggestion chips are the core's suggestions, not catalog items: they
    // are checked on their own (`chips`).
    if surface == "keyboard.bar", container.exists {
      // XCUITest lists a scroll view's buttons after their siblings. The bar's keys scroll, left
      // to right, and the last group (✓) is pinned after them.
      let keys = container.scrollViews.firstMatch.descendants(matching: .button)
        .allElementsBoundByIndex.sorted { $0.frame.minX < $1.frame.minX }
      let scrolling = Set(keys.map(\.identifier))
      buttons = keys + buttons.filter { !scrolling.contains($0.identifier) }
    }
    // A settings page's lists (theme cards, licences) are its content, not entries.
    return buttons.filter { button in
      !([Self.chip] + Self.content).contains { button.identifier.hasPrefix($0) }
    }
      .map { ["key": $0.identifier, "label": $0.label, "enabled": $0.isEnabled] }
  }

  /// The identifier prefix of a suggestion chip in the keyboard bar.
  private static let chip = "suggestion."
  /// The identifier prefixes of settings content inside a surface (`SettingControl`).
  private static let content = ["theme.variant.", "licence."]

  /// The suggestion chips drawn in the keyboard bar.
  private func chips() -> [XCUIElement] {
    app.descendants(matching: .any).matching(identifier: "keyboard.bar").firstMatch
      .descendants(matching: .button)
      .matching(NSPredicate(format: "identifier BEGINSWITH %@", Self.chip)).allElementsBoundByIndex
  }

  func testEveryStepShowsItsCatalogEntries() throws {
    let manifest = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "manifest", withExtension: "json"))
    struct Screen: Decodable {
      let id: String
      let key: String
    }
    struct Manifest: Decodable {
      let walk: [Step]
      let screens: [Screen]
    }
    let decoded = try JSONDecoder().decode(Manifest.self, from: Data(contentsOf: manifest))
    let walk = decoded.walk
    let keys = Dictionary(uniqueKeysWithValues: decoded.screens.map { ($0.id, $0.key) })
    var report: [[String: Any]] = []
    var mismatches: [String] = []
    for step in walk {
      app.launchArguments = ["-parityWalkStep", step.key]
      app.launch()
      let first = app.descendants(matching: .any).matching(identifier: step.surfaces[0].surface).firstMatch
      XCTAssertTrue(first.waitForExistence(timeout: 15), step.key)
      let surfaces = step.surfaces.map { ["surface": $0.surface, "items": items($0.surface)] }
      for (surface, shown) in zip(step.surfaces, surfaces) {
        let got = (shown["items"] as? [[String: Any]] ?? []).map { "\($0["key"]!) \($0["enabled"]!)" }
        let want = surface.items.map { "\($0.key) \($0.enabled)" }
        if got != want { mismatches.append("\(step.key) \(surface.surface): \(got), not \(want)") }
      }
      // The step's screen is the one presented (from S2: empty, a note in reading or editing, an
      // image), by its catalog key.
      let key = keys[step.screen] ?? step.screen
      let screen = app.descendants(matching: .any).matching(identifier: key).firstMatch
      if !screen.waitForExistence(timeout: 10) {
        mismatches.append("\(step.key): screen \(key) not shown")
      }
      if step.screen == "NoteEditing" {
        // The keyboard bar replaces the content bar while a note is edited with the keyboard up
        // (S3): the one the step does not list is not on screen either.
        for bar in ["keyboard.bar", "content.bar"] where !step.surfaces.contains(where: { $0.surface == bar }) {
          if app.descendants(matching: .any).matching(identifier: bar).firstMatch.exists {
            mismatches.append("\(step.key): \(bar) shown, not in the step")
          }
        }
        // A wiki link being typed: the core's suggestions are drawn in the keyboard bar, in place
        // of the keys, and each names a note whose name matches what was typed.
        let shown = chips()
        if let typed = step.typed, let open = typed.range(of: "[[") {
          let query = typed[open.upperBound...].lowercased()
          if shown.isEmpty { mismatches.append("\(step.key): no suggestions") }
          for chip in shown where !chip.label.lowercased().contains(query) {
            mismatches.append("\(step.key): suggestion \(chip.label) does not match \(query)")
          }
        } else if !shown.isEmpty {
          mismatches.append("\(step.key): suggestions shown with no link typed")
        }
      }
      report.append(["key": step.key, "screen": step.screen, "surfaces": surfaces])
      app.terminate()
    }
    let out = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent("../build/parity/ios.json").standardizedFileURL
    try FileManager.default.createDirectory(at: out.deletingLastPathComponent(), withIntermediateDirectories: true)
    let json = try JSONSerialization.data(
      withJSONObject: ["platform": "ios", "steps": report], options: [.prettyPrinted, .sortedKeys])
    try json.write(to: out)
    XCTAssertEqual(mismatches, [])
  }
}
