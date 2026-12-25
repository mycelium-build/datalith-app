#if targetEnvironment(simulator)
import XCTest

@testable import Datalith

final class PreferencesTests: XCTestCase {
  func testCatalogueAndReadableColors() throws {
    XCTAssertEqual(Preferences.builtIns.count, 30)
    for variant in Preferences.builtIns {
      XCTAssertEqual(variant.readableColors.textLink, variant.readableLink)
      XCTAssertEqual(variant.readableColors.textOnAccent, variant.readableOnAccent)
    }
    let preferences = Preferences()
    let previous = try XCTUnwrap(preferences.choices[true]?.variant)
    defer { preferences.select(previous) }
    preferences.select(try XCTUnwrap(Preferences.builtIns.first { $0.name == "Matrix" }))
    XCTAssertEqual(Preferences().choices[true]?.variant.square, true)
    preferences.select(try XCTUnwrap(Preferences.builtIns.first { $0.name == "Catppuccin Mocha" }))
    XCTAssertEqual(Preferences().choices[true]?.variant.square, false)
  }

  func testPersonalFileFallbackAndUndo() throws {
    let name = UUID().uuidString
    let url = URL.temporaryDirectory.appending(path: name + ".json")
    defer { try? FileManager.default.removeItem(at: url) }
    let preferences = Preferences()
    let previous = try XCTUnwrap(preferences.choices[false]?.variant)
    try Data("{".utf8).write(to: url)
    XCTAssertThrowsError(try Preferences.readTheme(url))
    try Data(repeating: 32, count: Int(themeImportLimit()) + 1).write(to: url)
    XCTAssertThrowsError(try Preferences.readTheme(url))
    let source = """
      {"name":"\(name)","themes":[{"mode":"light","colors":{"background":"#fdeaff","border":"bad value"}}]}
      """
    try Data(source.utf8).write(to: url)
    let theme = try Preferences.readTheme(url)
    defer {
      preferences.select(previous)
      _ = try? deleteTheme(family: theme.family, expected: theme.revision)
    }
    XCTAssertFalse(theme.ignored.isEmpty)
    preferences.loadPersonal()
    XCTAssertTrue(preferences.personal.contains { $0.family == name })
    preferences.select(try XCTUnwrap(theme.variants.first))
    XCTAssertEqual(Preferences().choices[false]?.variant.colors.surface, 0xfdeaffff)
    preferences.remove(theme)
    XCTAssertFalse(preferences.personal.contains { $0.family == name })
    XCTAssertEqual(preferences.choices[false]?.saved, name)
    XCTAssertEqual(preferences.choices[false]?.variant.name, "Datalith Light")
    XCTAssertNotNil(Preferences().choices[false]?.message)
    preferences.undo()
    XCTAssertEqual(Preferences().choices[false]?.variant.name, name)
    XCTAssertNil(preferences.choices[false]?.message)
    XCTAssertNil(preferences.error)
  }

  @MainActor func testOpeningModeAndCreation() async throws {
    let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let entry = try XCTUnwrap(fileTree(files: ["Note.md"], folders: []).first)
    let folder = Folder(root: root)
    let core = MobileVault(provider: folder, readOnly: false)
    let preferences = Preferences()
    let previous = preferences.opening.mode
    defer { preferences.setMode(previous) }
    for (mode, creating, editing) in [(OpeningMode.reading, false, false), (.reading, true, true),
                                      (.editing, false, true), (.editing, true, true)] {
      try Data((creating ? "" : "Contents").utf8).write(to: root.appending(path: entry.path))
      preferences.setMode(mode)
      let vault = Vault(core: core, identity: UUID().uuidString, folder: folder)
      XCTAssertEqual(vault.preferences.opening.mode, mode)
      vault.select(entry, creating: creating)
      for _ in 0..<200 where vault.current == nil || vault.busy || (editing && !vault.editing) {
        try await Task.sleep(for: .milliseconds(10))
      }
      XCTAssertEqual(vault.current, entry)
      XCTAssertEqual(vault.editing, editing)
      XCTAssertEqual(vault.newTitle != nil, creating)
    }
  }
}
#endif
#if targetEnvironment(simulator)

extension PreferencesTests {
  @MainActor func testShareGlyph() {
    let rows = ["   x", "  xxx", " x x x", "   x", "x  x  x", "x     x", "xxxxxxx"]
    XCTAssertEqual(Pixel("share").artworkImage.pngData(), FormatKey.pixels(rows).pngData())
  }
}
#endif
