import UIKit
import XCTest

@testable import Datalith

@MainActor final class FormatTests: XCTestCase {
  private func exercise(
    _ source: String, _ range: NSRange,
    _ body: (SourceEditor.Coordinator, UITextView) -> Void
  ) async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    try Data(source.utf8).write(to: root.appending(component: "Note.md"))
    let session = MobileVault(provider: Folder(root: root), readOnly: false)
    let save = try Autosave(
      session: session, identity: UUID().uuidString, path: "Note.md", source: source, directory: root)
    let editor = SourceEditor(document: save, note: true)
    let coordinator = editor.makeCoordinator()
    let view = editor.makeTextView(coordinator: coordinator)
    let window = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap {
      ($0 as? UIWindowScene)?.keyWindow
    }.first)
    window.addSubview(view)
    defer { view.removeFromSuperview() }
    view.frame = window.bounds
    view.selectedRange = range
    body(coordinator, view)
    let saved = await save.flush()
    XCTAssertTrue(saved)
    XCTAssertEqual(Array(save.value.utf8), Array(view.text.utf8))
  }

  func testHeadingAndTask() async throws {
    let source = "a\ne\u{301}\n👩‍💻\nb"
    try await exercise(source, NSRange(location: 2, length: 8)) { coordinator, view in
      for marker in ["# ", "## ", "### ", ""] {
        coordinator.perform(.heading, in: view)
        XCTAssertEqual(view.text, "a\n\(marker)e\u{301}\n\(marker)👩‍💻\nb")
      }
      coordinator.perform(.addTask, in: view)
      XCTAssertEqual(view.text, "a\n- [ ] e\u{301}\n- [ ] 👩‍💻\nb")
      coordinator.perform(.addTask, in: view)
      XCTAssertEqual(Array(view.text.utf8), Array(source.utf8))
      coordinator.perform(.undo, in: view)
      XCTAssertEqual(view.text, "a\n- [ ] e\u{301}\n- [ ] 👩‍💻\nb")
    }
  }
}
