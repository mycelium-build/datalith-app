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

extension FormatTests {
  func testHistoryMatchesSettledEdits() async throws {
    try await exercise("Note", NSRange(location: 4, length: 0)) { coordinator, view in
      var seed: UInt64 = 348_529
      var past: [String] = []
      var future: [String] = []
      var current = "Note"
      func record(_ value: String) {
        past.append(current)
        future.removeAll()
        current = value
      }
      @MainActor func predict() {
        view.setMarkedText("suffix", selectedRange: NSRange(location: 0, length: 0))
        XCTAssertEqual(coordinator.document.value, current)
      }
      for step in 0..<120 {
        seed = seed &* 6_364_136_223_846_793_005 &+ 1
        let choice = Int(seed >> 32) % 8
        // Move the caret between independent typing runs.
        view.selectedRange = NSRange(location: 0, length: 0)
        view.selectedRange = NSRange(location: current.utf16.count, length: 0)
        switch choice {
        case 0:
          view.insertText("é")
          view.insertText("a")
          record(current + "éa")
        case 1 where !current.isEmpty:
          view.deleteBackward()
          record(String(current.dropLast()))
        case 2:
          let pasted = " tree 🍋"
          view.insertText(pasted)
          record(current + pasted)
        case 3, 4:
          if choice == 3 { predict() }
          coordinator.perform(.addTask, in: view)
          record(current.hasPrefix("- [ ] ") ? String(current.dropFirst(6)) : "- [ ] " + current)
        case 5, 6:
          if choice == 5 { predict() }
          coordinator.perform(.undo, in: view)
          if let previous = past.popLast() {
            future.append(current)
            current = previous
          }
        default:
          view.undoManager?.redo()
          if let next = future.popLast() {
            past.append(current)
            current = next
          }
        }
        guard view.text == current && coordinator.document.value == current else {
          return XCTFail("Step \(step), action \(choice), expected \(current.debugDescription), saw \(view.text.debugDescription), saved \(coordinator.document.value.debugDescription)")
        }
      }
    }
  }
}

extension FormatTests {
  func testHistoryRestoresSelectionAndDropsReplacedRedo() async throws {
    let selection = NSRange(location: 2, length: 5)
    try await exercise("A 🍋abc end", selection) { coordinator, view in
      coordinator.perform(.bold, in: view)
      XCTAssertEqual(view.text, "A **🍋abc** end")
      let formatted = view.selectedRange
      view.undoManager?.undo()
      XCTAssertEqual(view.text, "A 🍋abc end")
      XCTAssertEqual(view.selectedRange, selection)
      coordinator.perform(.redo, in: view)
      XCTAssertEqual(view.selectedRange, formatted)
      XCTAssertEqual(view.text, "A **🍋abc** end")
      coordinator.perform(.undo, in: view)
      view.insertText("é")
      XCTAssertEqual(view.text, "A é end")
      XCTAssertFalse(view.undoManager?.canRedo == true)
      coordinator.perform(.undo, in: view)
      XCTAssertEqual(view.text, "A 🍋abc end")
      XCTAssertEqual(view.selectedRange, selection)
    }
  }
}

extension FormatTests {
  func testHistoryGroupsTypingAndClearsOnlyUnacceptedCompletion() async throws {
    try await exercise("A", NSRange(location: 1, length: 0)) { coordinator, view in
      view.insertText("b")
      view.insertText("c")
      view.setMarkedText("def", selectedRange: NSRange(location: 0, length: 0))
      XCTAssertEqual(view.undoManager?.undoCount, 1)
      XCTAssertTrue(coordinator.settleInput(view))
      XCTAssertEqual(view.text, "Abc")
      XCTAssertEqual(view.undoManager?.undoCount, 1)
      view.undoManager?.undo()
      XCTAssertEqual(view.text, "A")
      XCTAssertEqual(view.undoManager?.undoCount, 0)
      view.setMarkedText("xyz", selectedRange: NSRange(location: 0, length: 0))
      view.undoManager?.redo()
      XCTAssertEqual(view.text, "Abc")
      XCTAssertFalse(view.undoManager?.canRedo == true)
      view.selectedRange = NSRange(location: 1, length: 1)
      view.insertText("x")
      view.undoManager?.undo()
      XCTAssertEqual(view.text, "Abc")
      XCTAssertEqual(view.selectedRange, NSRange(location: 1, length: 1))
    }
  }
}

extension FormatTests {
  func testHistoryThroughResponderKeyCommands() async throws {
    try await exercise("A", NSRange(location: 1, length: 0)) { coordinator, view in
      XCTAssertTrue(view.becomeFirstResponder())
      coordinator.perform(.heading, in: view)
      XCTAssertEqual(view.text, "# A")
      for (modifiers, expected): (UIKeyModifierFlags, String) in [
        (.command, "A"), ([.command, .shift], "# A")
      ] {
        guard let command = view.keyCommands?.first(where: {
          $0.input == "z" && $0.modifierFlags == modifiers
        }), let action = command.action else { return XCTFail("Missing shortcut") }
        XCTAssertTrue(UIApplication.shared.sendAction(action, to: nil, from: command, for: nil))
        XCTAssertEqual(view.text, expected)
        XCTAssertEqual(coordinator.document.value, expected)
      }
    }
  }
}

extension FormatTests {
  func testAdjacentToolbarKeysOnNarrowScreens() async throws {
    try await exercise("A", NSRange(location: 1, length: 0)) { coordinator, view in
      coordinator.update(view)
      let bar = coordinator.toolbar
      view.addSubview(bar)
      defer { bar.removeFromSuperview() }
      for width: CGFloat in [320, 375, 390, 402] {
        bar.frame = CGRect(x: 0, y: 0, width: width, height: Tokens.rowIos)
        bar.layoutIfNeeded()
        let buttons = (bar.items ?? []).compactMap(\.customView).flatMap {
          $0 is UIStackView ? $0.subviews.compactMap { $0 as? UIButton } : [$0]
        }.sorted { $0.convert($0.bounds, to: bar).minX < $1.convert($1.bounds, to: bar).minX }
        for key in buttons {
          XCTAssertFalse(key.point(inside: CGPoint(x: -0.5, y: key.bounds.midY), with: nil))
          XCTAssertFalse(key.point(inside: CGPoint(x: key.bounds.maxX + 0.5, y: key.bounds.midY), with: nil))
        }
        let frames = buttons.map { $0.convert($0.bounds, to: bar) }
        XCTAssertEqual(frames.count, 9)
        for (left, right) in zip(frames, frames.dropFirst()) {
          XCTAssertEqual(left.maxX, right.minX, accuracy: 0.01, "width \(width)")
        }
      }
    }
  }
}
