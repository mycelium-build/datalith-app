import Testing
import UIKit

@testable import DatalithDuo

@MainActor @Test func undoReplaceAllRestoresTheInsertionPoint() throws {
  let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
  let window = UIWindow(windowScene: scene)
  let root = UIViewController()
  window.rootViewController = root
  window.makeKeyAndVisible()
  defer { window.isHidden = true }
  let editor = UITextView(frame: root.view.bounds)
  root.view.addSubview(editor)
  let original = "A pear and a pear. 🍐"
  editor.text = original
  editor.becomeFirstResponder()
  let cursor = NSRange(location: 2, length: 0)
  editor.selectedRange = cursor
  let controls = EditorControls(path: "Fruit.md", catalog: try documentationCatalog())
  controls.connect(editor)
  controls.replaceAll(TextMatches("pear", in: original).ranges, with: "plum")
  #expect(editor.text == "A plum and a plum. 🍐")
  controls.history(redo: false)
  #expect(editor.text == original)
  #expect(editor.selectedRange == cursor)
  editor.insertText("X")
  #expect(editor.text == "A Xpear and a pear. 🍐")
}

@MainActor @Test func movingLinesKeepsBothEmoji() throws {
  let editor = UITextView()
  editor.text = "- 🍎 Apples\n- 🍞 Bread"
  let controls = EditorControls(path: "Food.md", catalog: try documentationCatalog())
  controls.connect(editor)
  editor.selectedRange = NSRange(location: 17, length: 0)
  controls.format(.moveUp)
  #expect(editor.text == "- 🍞 Bread\n- 🍎 Apples")
}

@MainActor @Test func selectionEdgesKeepTheLastCharacterWhole() throws {
  let editor = UITextView()
  editor.text = "a🍎b"
  let controls = EditorControls(path: "Fruit.md", catalog: try documentationCatalog())
  controls.connect(editor)
  editor.selectedRange = NSRange(location: 1, length: 0)
  controls.toggleSelection()
  controls.move(.left, edge: .start)
  controls.move(.right, edge: .end)
  #expect(editor.selectedRange == NSRange(location: 0, length: 3))
  controls.move(.right, edge: .start)
  controls.move(.right, edge: .start)
  controls.move(.left, edge: .end)
  #expect(editor.selectedRange == NSRange(location: 1, length: 2))
}
