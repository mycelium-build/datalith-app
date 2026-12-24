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

extension FormatTests {
  func testFormattingSelectionAndUndo() async throws {
    let source = "a\ne\u{301}\n🍋\nb"
    let selection = NSRange(location: 2, length: 5)
    let cases: [(PanelKey, String)] = [
      (.style(.h1), "# e\u{301}\n# 🍋"),
      (.style(.h2), "## e\u{301}\n## 🍋"),
      (.style(.h3), "### e\u{301}\n### 🍋"),
      (.style(.h4), "#### e\u{301}\n#### 🍋"),
      (.style(.h5), "##### e\u{301}\n##### 🍋"),
      (.command(.bold), "**e\u{301}**\n**🍋**"),
      (.command(.italic), "*e\u{301}*\n*🍋*"),
      (.command(.link), "[[e\u{301}]]\n[[🍋]]"),
      (.style(.strike), "~~e\u{301}~~\n~~🍋~~"),
      (.style(.inlineCode), "`e\u{301}`\n`🍋`"),
      (.style(.codeBlock), "```\ne\u{301}\n🍋\n```"),
      (.style(.quote), "> e\u{301}\n> 🍋"),
      (.style(.bullet), "- e\u{301}\n- 🍋"),
      (.style(.number), "1. e\u{301}\n2. 🍋"),
      (.command(.addTask), "- [ ] e\u{301}\n- [ ] 🍋"),
    ]
    try await exercise(source, selection) { coordinator, view in
      for (key, expected) in cases {
        view.selectedRange = selection
        coordinator.performPanel(key, in: view)
        XCTAssertEqual(Array(view.text.utf8), Array("a\n\(expected)\nb".utf8), key.name)
        XCTAssertGreaterThanOrEqual(view.selectedRange.length, selection.length)
        coordinator.perform(.undo, in: view)
        XCTAssertEqual(Array(view.text.utf8), Array(source.utf8), key.name)
      }
    }
  }

  func testParagraphsAndUndo() async throws {
    let cases: [(PanelKey, String, String)] = [
      (.style(.plain), "a\n## é\n## 🍋", "a\né\n🍋"),
      (.style(.moveUp), "a\né\n🍋", "é\n🍋\na"),
      (.style(.moveDown), "a\né\n🍋\nz", "a\nz\né\n🍋"),
      (.command(.indent), "- a\n- é\n- 🍋", "- a\n  - é\n  - 🍋"),
      (.command(.outdent), "- a\n  - é\n  - 🍋", "- a\n- é\n- 🍋"),
    ]
    for (key, source, expected) in cases {
      let start = (source as NSString).range(of: "é").location
      let end = NSMaxRange((source as NSString).range(of: "🍋"))
      try await exercise(source, NSRange(location: start, length: end - start)) { coordinator, view in
        coordinator.performPanel(key, in: view)
        XCTAssertEqual(view.text, expected, key.name)
        XCTAssertEqual((view.text as NSString).substring(with: view.selectedRange).first, "é")
        coordinator.perform(.undo, in: view)
        XCTAssertEqual(view.text, source, key.name)
      }
    }
  }

  func testCaretKeys() async throws {
    let source = "🍋\nété déjà\nfin"
    try await exercise(source, NSRange(location: 3, length: 0)) { coordinator, view in
      for (key, position) in [(TextKey.nextWord, 6), (.lineEnd, 11), (.previousWord, 7), (.lineStart, 3)] {
        coordinator.perform(key, in: view)
        XCTAssertEqual(view.selectedRange, NSRange(location: position, length: 0))
        XCTAssertEqual(view.text, source)
      }
    }
  }
}
