import XCTest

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
      self.app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    try "# Orchard\n\nA field note.".write(to: vault.appendingPathComponent("Sample.md"), atomically: true, encoding: .utf8)
    app.launchEnvironment["DatalithSettingsSuite"] = UUID().uuidString
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Sample.md"]
    app.launch()
    openSettings()
  }

  private func openSettings() {
    let toolbar = app.descendants(matching: .any)["sidebar.toolbar"]
    let gear = toolbar.buttons["settings.open"]
    if !gear.waitForExistence(timeout: 3) || !gear.isHittable { app.swipeRight() }
    XCTAssertTrue(gear.waitForExistence(timeout: 5))
    gear.tap()
    XCTAssertTrue(app.buttons["settings.openMode"].waitForExistence(timeout: 5))
  }

  private func back() { app.navigationBars.buttons.element(boundBy: 0).tap() }

  private func keepScreen(_ name: String) {
    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = name
    capture.lifetime = .keepAlways
    add(capture)
  }

  func testOpenModeControlsNextNoteAndPersists() throws {
    try launch()
    // S2 review: "Open notes in" in the core's words, first, under General as on Android.
    let row = app.buttons["settings.openMode"]
    XCTAssertTrue(row.label.contains("Open notes in"), row.label)
    let general = app.staticTexts["General"].frame.minY
    let appearance = app.staticTexts["Appearance"].frame.minY
    XCTAssertLessThan(general, row.frame.minY)
    XCTAssertLessThan(row.frame.minY, appearance)
    row.tap()
    XCTAssertTrue(app.buttons["Reading"].isSelected)
    app.buttons["Editing"].tap()
    app.terminate()
    app.launch()
    XCTAssertTrue(app.textViews["noteEditor"].waitForExistence(timeout: 10))
  }

  func testThemeAppliesToOneSlotAndSurvivesRelaunch() throws {
    try launch()
    app.buttons["settings.theme"].tap()
    let find = app.textFields["Search themes"]
    find.tap()
    find.typeText("Gruvbox\n")
    app.buttons["Preview Gruvbox Dark"].tap()
    let dark = app.buttons["theme.apply.Gruvbox Dark"]
    XCTAssertFalse(dark.isSelected)
    dark.tap()
    XCTAssertTrue(dark.isSelected)
    app.buttons["Preview Gruvbox Light"].tap()
    XCTAssertFalse(app.buttons["theme.apply.Gruvbox Light"].isSelected)
    app.terminate()
    app.launch()
    openSettings()
    app.buttons["settings.theme"].tap()
    app.segmentedControls.buttons["Dark"].tap()
    find.tap()
    find.typeText("Gruvbox\n")
    XCTAssertTrue(dark.waitForExistence(timeout: 5))
    XCTAssertTrue(dark.isSelected)
  }

  func testChangingThemeRepaintsTheVisibleTitleBar() throws {
    try launch()
    app.buttons["settings.theme"].tap()
    app.segmentedControls.buttons["Light"].tap()
    let search = app.textFields["Search themes"]
    search.tap()
    search.typeText("Solarized\n")
    let titleBar = app.navigationBars.containing(.staticText, identifier: "Theme").firstMatch
    XCTAssertTrue(titleBar.waitForExistence(timeout: 4))
    let before = titleBar.screenshot()
    keepScreen("theme-before-apply")
    let theme = app.buttons["theme.apply.Solarized Light"]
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
    app.buttons["settings.theme"].tap()
    app.segmentedControls.buttons["Light"].tap()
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
    let card = app.buttons["theme.apply.Orchard Day"]
    XCTAssertTrue(card.waitForExistence(timeout: 5))
    card.tap()
    XCTAssertTrue(card.isSelected)
    keepScreen("Imported Orchard theme")
    pick("Broken")
    XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(
      format: "label BEGINSWITH %@", "Couldn’t import theme.")).firstMatch.waitForExistence(timeout: 5))
    keepScreen("Invalid theme error")
    XCTAssertTrue(card.isSelected)
    closeGallery()
    try assertReaderColor([0xdc, 0xcb, 0xdd])
  }

  private func closeGallery() {
    back()
    let done = app.navigationBars.buttons["Done"]
    if done.isHittable { done.tap() } else { back() }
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
    app.buttons["settings.theme"].tap()
    XCTAssertTrue(app.segmentedControls.buttons["System"].isSelected)
    let query = app.textFields["Search themes"]
    query.tap()
    query.typeText("Gruvbox\n")
    for mode in ["Light", "Dark"] {
      app.buttons["Preview Gruvbox " + mode].tap()
      app.buttons["theme.apply.Gruvbox " + mode].tap()
    }
    closeGallery()
    try assertReaderColor([0xfb, 0xf1, 0xc7])
    device.appearance = .dark
    try assertReaderColor([0x1d, 0x20, 0x21])
    device.appearance = .light
    try assertReaderColor([0xfb, 0xf1, 0xc7])
  }

  func testFontOverrideIsPerVariantAndResettable() throws {
    try launch()
    app.buttons["settings.fonts"].tap()
    app.segmentedControls.buttons["Light"].tap()
    let roles = ["interface", "reading", "headings", "code"]
    func value(_ role: String) -> String {
      let row = app.buttons["fonts." + role]
      return row.label + " " + (row.value as? String ?? "")
    }
    let defaults = roles.map(value)
    keepScreen("Default light fonts")
    for (index, role) in roles.enumerated() {
      app.buttons["fonts." + role].tap()
      let family = app.buttons["font.American Typewriter"]
      XCTAssertTrue(family.waitForExistence(timeout: 4))
      family.tap()
      XCTAssertTrue(value(role).contains("American Typewriter"))
      for other in roles.indices where other > index {
        XCTAssertEqual(value(roles[other]), defaults[other])
      }
    }
    app.segmentedControls.buttons["Dark"].tap()
    keepScreen("Dark fonts after light overrides")
    XCTAssertFalse(roles.map(value).contains { $0.contains("American Typewriter") })
    app.segmentedControls.buttons["Light"].tap()
    XCTAssertTrue(roles.map(value).allSatisfy { $0.contains("American Typewriter") })
    keepScreen("Four light font overrides")
    app.buttons["Reset to theme defaults"].tap()
    XCTAssertEqual(roles.map(value), defaults)
    keepScreen("Reset light fonts")
  }

  func testLicensesOpenFullTexts() throws {
    try launch()
    let identity = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", "Datalith Native")).firstMatch
    XCTAssertTrue(identity.exists)
    app.buttons["settings.licenses"].tap()
    let mit = app.buttons["MIT License (Datalith)"]
    XCTAssertTrue(mit.waitForExistence(timeout: 5))
    keepScreen("Licenses list")
    mit.tap()
    XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Permission is hereby granted")).firstMatch.exists)
    keepScreen("Datalith license")
    back()
    let font = app.buttons["Pixeloid Sans"]
    for _ in 0..<4 where !font.isHittable { app.swipeUp() }
    font.tap()
    XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "SIL OPEN FONT LICENSE")).firstMatch.exists)
  }
}
