import XCTest

/// Settings from the core's schema (S8): rows by their setting key, the theme gallery's cards by
/// `theme.variant.<name>`, the licences by their title.
@MainActor
final class SettingsTests: XCTestCase {
  private let app = XCUIApplication()
  private var vault: URL!

  private func launch(in directory: URL = FileManager.default.temporaryDirectory) throws {
    continueAfterFailure = false
    vault = directory.appendingPathComponent("Settings-" + UUID().uuidString, isDirectory: true)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    let root = try XCTUnwrap(vault)
    addTeardownBlock { @MainActor in
      // The next test, of any class, starts from the defaults again.
      self.app.terminate()
      self.app.launchArguments = ["-freshPrefs"]
      self.app.launch()
      self.app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    try "# Orchard\n\nA field note.".write(to: vault.appendingPathComponent("Sample.md"), atomically: true, encoding: .utf8)
    app.launchEnvironment["DatalithSettingsSuite"] = UUID().uuidString
    // Each test starts from the core's defaults; a relaunch inside a test keeps what it set.
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Sample.md", "-freshPrefs"]
    app.launch()
    app.launchArguments.removeAll { $0 == "-freshPrefs" }
    openSettings()
  }

  private func openSettings() {
    let toolbar = app.descendants(matching: .any)["sidebar.toolbar"]
    let gear = toolbar.buttons["settings.open"]
    if !gear.waitForExistence(timeout: 3) || !gear.isHittable { app.swipeOpenDrawer() }
    XCTAssertTrue(gear.waitForExistence(timeout: 5))
    gear.tap()
    XCTAssertTrue(app.buttons["general.open_mode"].waitForExistence(timeout: 5))
  }

  private func back() { app.navigationBars.buttons.element(boundBy: 0).tap() }

  private func keepScreen(_ name: String) {
    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = name
    capture.lifetime = .keepAlways
    add(capture)
  }

  /// Picks `option` in the choice row `key`: a segment of its segmented control, or an entry of
  /// its menu.
  private func choose(_ key: String, _ option: String) {
    let segments = app.segmentedControls[key]
    if segments.exists {
      segments.buttons[option].tap()
      return
    }
    app.buttons[key].tap()
    let item = app.buttons[option].firstMatch
    XCTAssertTrue(item.waitForExistence(timeout: 4), "\(option) in \(key)")
    item.tap()
  }

  /// Scrolls the page until `element` can be tapped.
  private func reach(_ element: XCUIElement) {
    for _ in 0..<12 where !(element.exists && element.isHittable) { app.swipeUp() }
    XCTAssertTrue(element.isHittable, element.debugDescription)
  }

  private func card(_ variant: String) -> XCUIElement { app.buttons["theme.variant." + variant] }

  private func preview(_ variant: String) {
    let chip = app.buttons["theme.variant.preview." + variant]
    reach(chip)
    chip.tap()
  }

  func testOpenModeControlsNextNoteAndPersists() throws {
    try launch()
    // "Open notes in" in the core's words, first, under General (decision 16).
    let row = app.buttons["general.open_mode"]
    XCTAssertEqual(row.label, "Open notes in")
    XCTAssertEqual(row.value as? String, "Reading")
    let general = app.staticTexts["General"].frame.minY
    let appearance = app.staticTexts["Appearance"].frame.minY
    XCTAssertLessThan(general, row.frame.minY)
    XCTAssertLessThan(row.frame.minY, appearance)
    choose("general.open_mode", "Editing")
    XCTAssertTrue(app.buttons["general.open_mode"].waitForExistence(timeout: 4))
    XCTAssertEqual(app.buttons["general.open_mode"].value as? String, "Editing")
    app.terminate()
    app.launch()
    XCTAssertTrue(app.textViews["noteEditor"].waitForExistence(timeout: 10))
  }

  func testThemeAppliesToOneSlotAndSurvivesRelaunch() throws {
    try launch()
    app.buttons["appearance.theme"].tap()
    // No search field: the gallery is a short scroll (§11).
    XCTAssertFalse(app.textFields.firstMatch.exists)
    preview("Gruvbox Dark")
    let dark = card("Gruvbox Dark")
    XCTAssertFalse(dark.isSelected)
    dark.tap()
    XCTAssertTrue(dark.isSelected)
    preview("Gruvbox Light")
    XCTAssertFalse(card("Gruvbox Light").isSelected)
    app.terminate()
    app.launch()
    openSettings()
    app.buttons["appearance.theme"].tap()
    choose("theme.mode", "Dark")
    reach(dark)
    XCTAssertTrue(dark.isSelected)
  }

  func testChangingThemeRepaintsTheVisibleTitleBar() throws {
    try launch()
    app.buttons["appearance.theme"].tap()
    choose("theme.mode", "Light")
    let theme = card("Solarized Light")
    reach(theme)
    let titleBar = app.navigationBars.firstMatch
    XCTAssertTrue(titleBar.waitForExistence(timeout: 4))
    let before = titleBar.screenshot()
    keepScreen("theme-before-apply")
    theme.tap()
    XCTAssertTrue(theme.isSelected)
    XCTAssertNotEqual(before.pngRepresentation, titleBar.screenshot().pngRepresentation)
    keepScreen("theme-after-apply")
  }

  // Put fixtures in the simulator Files app's local provider, where the system
  // document picker can enumerate them. Only our unique vault is removed.
  private func filesRoot() throws -> URL {
    let path = try XCTUnwrap(ProcessInfo.processInfo.environment["SIMULATOR_SHARED_RESOURCES_DIRECTORY"])
    let groups = URL(fileURLWithPath: path).appendingPathComponent("Containers/Shared/AppGroup")
    let dirs = try FileManager.default.contentsOfDirectory(at: groups, includingPropertiesForKeys: nil)
    for dir in dirs {
      let metadata = dir.appendingPathComponent(".com.apple.mobile_container_manager.metadata.plist")
      if let bytes = try? Data(contentsOf: metadata),
         let values = try? PropertyListSerialization.propertyList(from: bytes, format: nil) as? [String: Any],
         values["MCMMetadataIdentifier"] as? String == "group.com.apple.FileProvider.LocalStorage" {
        return dir.appendingPathComponent("File Provider Storage", isDirectory: true)
      }
    }
    throw NSError(domain: "SettingsTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "Files local storage was unavailable"])
  }

  func testImportValidAndInvalidThemeThroughFiles() throws {
    try launch(in: filesRoot())
    for name in ["Orchard", "Broken"] {
      let fixture = try XCTUnwrap(Bundle(for: Self.self).url(forResource: name, withExtension: "json"))
      try FileManager.default.copyItem(at: fixture, to: vault.appendingPathComponent(name + ".json"))
    }
    app.buttons["appearance.theme"].tap()
    choose("theme.mode", "Light")
    func pick(_ name: String) {
      app.buttons["theme.import"].tap()
      let file = app.cells.matching(NSPredicate(format: "identifier BEGINSWITH %@", name + ".json")).firstMatch
      // Files opens the vault supplied as the default directory. Its remote
      // view can appear several seconds before the local provider publishes its cells.
      XCTAssertTrue(file.waitForExistence(timeout: 20), "Expected \(name) in the vault’s Files picker")
      file.tap()
      let open = app.buttons["DOCPicker.actionButton"]
      if open.exists && open.isHittable { open.tap() }
    }
    pick("Orchard")
    let card = card("Orchard Day")
    XCTAssertTrue(card.waitForExistence(timeout: 5))
    card.tap()
    XCTAssertTrue(card.isSelected)
    keepScreen("Imported Orchard theme")
    pick("Broken")
    XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(
      format: "label BEGINSWITH %@", "Couldn’t import theme.")).firstMatch.waitForExistence(timeout: 5))
    keepScreen("Invalid theme error")
    XCTAssertTrue(card.isSelected)
    closeSettings()
    try assertReaderColor([0xdc, 0xcb, 0xdd])
  }

  /// Back to the note: each page of Settings pops.
  private func closeSettings() {
    let page = app.descendants(matching: .any)
      .matching(NSPredicate(format: "identifier BEGINSWITH %@", "settings.page.")).firstMatch
    for _ in 0..<3 where page.exists { back() }
    let scrim = app.buttons["closeSidebar"]
    if scrim.isHittable { scrim.tap() }
  }

  // Read a blank part of the already-mounted TextKit reader in sRGB.
  private func assertReaderColor(_ expectedRGB: [UInt8]) throws {
    let reader = app.textViews["note.reading"]
    XCTAssertTrue(reader.waitForExistence(timeout: 5))
    let image = try XCTUnwrap(reader.screenshot().image.cgImage)
    let rect = CGRect(x: image.width / 2, y: image.height * 2 / 3, width: 1, height: 1)
    let pixel = try XCTUnwrap(image.cropping(to: rect))
    var rgba = [UInt8](repeating: 0, count: 4)
    let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
    try rgba.withUnsafeMutableBytes { bytes in
      let context = try XCTUnwrap(CGContext(data: bytes.baseAddress, width: 1, height: 1,
        bitsPerComponent: 8, bytesPerRow: 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
      context.draw(pixel, in: CGRect(x: 0, y: 0, width: 1, height: 1))
    }
    for (actual, expected) in zip(rgba, expectedRGB) {
      XCTAssertLessThanOrEqual(abs(Int(actual) - Int(expected)), 3)
    }
  }

  func testSystemSlotsRespondToDeviceAppearanceInTheOpenNote() throws {
    let device = XCUIDevice.shared
    let original = device.appearance
    defer { device.appearance = original }
    device.appearance = .light
    try launch()
    app.buttons["appearance.theme"].tap()
    XCTAssertTrue(app.segmentedControls["theme.mode"].buttons["System"].isSelected)
    for mode in ["Light", "Dark"] {
      preview("Gruvbox " + mode)
      card("Gruvbox " + mode).tap()
    }
    closeSettings()
    try assertReaderColor([0xfb, 0xf1, 0xc7])
    device.appearance = .dark
    try assertReaderColor([0x1d, 0x20, 0x21])
    device.appearance = .light
    try assertReaderColor([0xfb, 0xf1, 0xc7])
  }

  func testFontOverrideIsPerVariantAndResettable() throws {
    try launch()
    app.buttons["appearance.fonts"].tap()
    choose("fonts.variant", "Datalith Light")
    let roles = ["interface", "reading", "headings", "code"]
    func value(_ role: String) -> String {
      let row = app.buttons["fonts." + role]
      return row.label + " " + (row.value as? String ?? "")
    }
    let defaults = roles.map(value)
    keepScreen("Default light fonts")
    for (index, role) in roles.enumerated() {
      app.buttons["fonts." + role].tap()
      // The same five families on both platforms (§11).
      XCTAssertEqual(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'font.'")).count, 5)
      let family = app.buttons["font.serif"]
      XCTAssertTrue(family.waitForExistence(timeout: 4))
      family.tap()
      XCTAssertTrue(app.buttons["fonts." + role].waitForExistence(timeout: 4))
      XCTAssertTrue(value(role).contains("System serif"))
      for other in roles.indices where other > index {
        XCTAssertEqual(value(roles[other]), defaults[other])
      }
    }
    choose("fonts.variant", "Datalith Dark")
    keepScreen("Dark fonts after light overrides")
    XCTAssertFalse(roles.map(value).contains { $0.contains("System serif") })
    choose("fonts.variant", "Datalith Light")
    XCTAssertTrue(roles.map(value).allSatisfy { $0.contains("System serif") })
    keepScreen("Four light font overrides")
    XCTAssertEqual(app.buttons["fonts.reset"].label, "Reset to theme defaults")
    app.buttons["fonts.reset"].tap()
    XCTAssertEqual(roles.map(value), defaults)
    keepScreen("Reset light fonts")
  }

  func testLicensesOpenFullTexts() throws {
    try launch()
    let identity = app.buttons["about.version"]
    XCTAssertEqual(identity.label, "Datalith")
    XCTAssertFalse((identity.value as? String ?? "").isEmpty)
    reach(app.buttons["about.licences"])
    app.buttons["about.licences"].tap()
    // One list, Datalith's own licence first (§11).
    let mit = app.buttons["licence.0"]
    XCTAssertTrue(mit.waitForExistence(timeout: 5))
    XCTAssertEqual(mit.label, "MIT License (Datalith)")
    keepScreen("Licenses list")
    mit.tap()
    XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Permission is hereby granted"))
      .firstMatch.waitForExistence(timeout: 5))
    keepScreen("Datalith license")
    app.swipeDown(velocity: .fast)
    let font = app.buttons["Pixeloid Sans"]
    XCTAssertTrue(app.buttons["licence.0"].waitForExistence(timeout: 5))
    reach(font)
    font.tap()
    XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "SIL OPEN FONT LICENSE"))
      .firstMatch.waitForExistence(timeout: 5))
  }
}
