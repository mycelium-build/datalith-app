import XCTest

@testable import Datalith

/// Bold and Italic toggle around a selection or the caret, counted in UTF-16 as the text view
/// counts (a non-BMP character included). Rewritten for S3I: the toggle is the core's
/// (`EditorSession.command`), applied by the note editor's text view.
@MainActor
final class EmphasisTests: XCTestCase {
  func testToggleAroundSelectionOrCaret() throws {
    let core = Core.shared
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: vault) }
    let word = "Formatme🖋"
    let raw = "à " + word
    try raw.write(to: vault.appendingPathComponent("Emphasis.md"), atomically: true, encoding: .utf8)
    func waitFor(_ what: String, _ condition: () -> Bool) {
      let until = Date().addingTimeInterval(15)
      while !condition() {
        if Date() >= until { return XCTFail("timed out: \(what)") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.02))
      }
    }
    core.dispatch(
      .vaultPicked(grant: try IosPlatform.grant(for: vault), name: vault.lastPathComponent))
    waitFor("the tree") {
      core.store.sidebar.vaultName == vault.lastPathComponent
        && core.store.sidebar.rows.contains { $0.path == "Emphasis.md" }
    }
    core.dispatch(.fileOpened(path: "Emphasis.md"))
    waitFor("reading") {
      if case .noteReading = core.store.document.body { return core.store.document.path == "Emphasis.md" }
      return false
    }
    core.dispatch(.command(id: .noteEdit))
    waitFor("the editor") { core.editor?.view?.window != nil }
    let link = try XCTUnwrap(core.editor)
    let view = try XCTUnwrap(link.view)
    defer { core.dispatch(.editorKeyboardDone) }
    let original = (raw as NSString).range(of: word)
    for (command, marker) in [(CommandId.editorItalic, "*"), (.editorBold, "**")] {
      view.selectedRange = original
      link.command(command)
      let marked = "à " + marker + word + marker
      XCTAssertEqual(view.text, marked)
      let inner = NSRange(location: original.location + marker.utf16.count, length: original.length)
      XCTAssertEqual(view.selectedRange, inner)
      let caret = NSRange(location: inner.location + 3, length: 0)
      let run = (marked as NSString).range(of: marker + word + marker)
      for selected in [inner, run, caret] {
        view.selectedRange = selected
        link.command(command)
        XCTAssertEqual(view.text, raw, "\(marker) \(selected)")
        XCTAssertEqual(
          view.selectedRange,
          selected == caret ? NSRange(location: original.location + 3, length: 0) : original)
        XCTAssertEqual(link.session.text(), raw)
        view.selectedRange = original
        link.command(command)
        XCTAssertEqual(view.text, marked)
      }
      view.selectedRange = inner
      link.command(command)
      XCTAssertEqual(view.text, raw)
    }
  }
}
