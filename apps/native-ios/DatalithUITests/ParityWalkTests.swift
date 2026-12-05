import XCTest

/// The parity walk (architecture §12.7): every walk state of the manifest, and the catalog entries
/// the app offers there (identifier, label, enabled), wherever it placed them, written to
/// apps/native-ios/build/parity/ios.json. Parity is per function: the host compares sets.
@MainActor
final class ParityWalkTests: XCTestCase {
  private struct Step: Decodable {
    struct Entry: Decodable {
      let key: String
      let label: String?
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

  /// What the screen offers of the catalog (architecture §12: parity per function): each entry
  /// found anywhere on screen by its key (its accessibility identifier), whatever container the app
  /// put it in, then by its label inside a segmented control, whose segments carry no identifier.
  /// Entries of other screens visible beside it (the docked sidebar of a wide layout) are not the
  /// step's and are not read.
  private func offered(_ step: Step, strings: [String: String]) -> [[String: Any]] {
    let wanted = step.surfaces.flatMap(\.items)
    if step.surfaces.contains(where: { $0.surface == "sheet.vaults.row" }) { revealVaultRowActions() }
    var found: [[String: Any]] = []
    var seen = Set<String>()
    for entry in wanted where !seen.contains(entry.key) {
      let byKey = app.descendants(matching: .any).matching(identifier: entry.key).firstMatch
      let element: XCUIElement? =
        if byKey.exists { byKey } else {
          app.segmentedControls.buttons
            .matching(NSPredicate(format: "label == %@", strings[entry.label ?? ""] ?? ""))
            .allElementsBoundByIndex.first
        }
      guard let element, element.exists else { continue }
      seen.insert(entry.key)
      found.append(["key": entry.key, "label": element.label, "enabled": element.isEnabled])
    }
    return found
  }

  /// A recent vault's actions are its swipe actions: the swipe reveals them.
  private func revealVaultRowActions() {
    let row = app.buttons["sheet.vaults.recent"].firstMatch
    guard row.waitForExistence(timeout: 10) else { return }
    let start = row.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
    start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: -120, dy: 0)))
    _ = app.collectionViews.firstMatch.buttons.element(boundBy: 0).waitForExistence(timeout: 3)
  }

  /// The identifier prefix of a suggestion chip in the keyboard bar.
  private static let chip = "suggestion."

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
      let strings: [String: String]
    }
    let decoded = try JSONDecoder().decode(Manifest.self, from: Data(contentsOf: manifest))
    let walk = decoded.walk
    let keys = Dictionary(uniqueKeysWithValues: decoded.screens.map { ($0.id, $0.key) })
    var report: [[String: Any]] = []
    var mismatches: [String] = []
    defer { XCUIDevice.shared.orientation = .portrait }
    for step in walk {
      // A wide step on a phone is the phone sideways, where it docks the sidebar: upright, the
      // two panes' toolbars would not fit and would fold their items into an overflow menu.
      let wide = step.key.hasSuffix(".wide") && UIDevice.current.userInterfaceIdiom == .phone
      XCUIDevice.shared.orientation = wide ? .landscapeLeft : .portrait
      app.launchArguments = ["-parityWalkStep", step.key]
      app.launch()
      let key = keys[step.screen] ?? step.screen
      let first = step.surfaces.flatMap(\.items).first.map(\.key) ?? key
      XCTAssertTrue(app.descendants(matching: .any).matching(identifier: first).firstMatch
        .waitForExistence(timeout: 15), step.key)
      let shown = offered(step, strings: decoded.strings)
      let got = Set(shown.map { "\($0["key"]!) \($0["enabled"]!)" })
      let want = Set(step.surfaces.flatMap(\.items).map { "\($0.key) \($0.enabled)" })
      if got != want {
        mismatches.append("\(step.key): missing \(want.subtracting(got).sorted()), extra \(got.subtracting(want).sorted())")
      }
      // The step's screen is the one presented (from S2: empty, a note in reading or editing, an
      // image), by its catalog key.
      let screen = app.descendants(matching: .any).matching(identifier: key).firstMatch
      if !screen.waitForExistence(timeout: 10) {
        mismatches.append("\(step.key): screen \(key) not shown")
      }
      if step.screen == "NoteEditing" {
        // The keyboard bar replaces the content bar while a note is edited with the keyboard up
        // (S3): the keyboard bar shows only then.
        let bar = "keyboard.bar"
        if !step.surfaces.contains(where: { $0.surface == bar }),
          app.descendants(matching: .any).matching(identifier: bar).firstMatch.exists
        {
          mismatches.append("\(step.key): \(bar) shown, not in the step")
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
      report.append(["key": step.key, "screen": step.screen,
                     "surfaces": [["surface": "offered", "items": shown]]])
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
