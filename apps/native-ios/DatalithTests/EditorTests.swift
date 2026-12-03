import SwiftUI
import XCTest

@testable import Datalith

/// The note editor on the core's EditorSession (S3I), in the app, on the real core: the text view
/// the app mounts for a note in editing, driven through UIKit's text input as a keyboard, an input
/// method or dictation would.
@MainActor
final class EditorTests: XCTestCase {
  private var vault: URL!
  private var core: Core { Core.shared }

  override func setUpWithError() throws {
    try super.setUpWithError()
    vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
  }

  override func tearDownWithError() throws {
    if case .noteEditing = core.store.document.body { core.dispatch(.editorKeyboardDone) }
    waitFor("reading") {
      if case .noteEditing = core.store.document.body { return false }
      return true
    }
    try? FileManager.default.removeItem(at: vault)
    try super.tearDownWithError()
  }

  private func waitFor(_ what: String, timeout: TimeInterval = 15, _ condition: () -> Bool) {
    let until = Date().addingTimeInterval(timeout)
    while !condition() {
      if Date() >= until {
        XCTFail("timed out: \(what); body \(core.store.document.body), path \(String(describing: core.store.document.path)), toasts \(core.store.shell.toasts.map(\.text))")
        return
      }
      RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    }
  }

  private func write(_ file: String, _ text: String) throws {
    try text.write(to: vault.appendingPathComponent(file), atomically: true, encoding: .utf8)
  }

  private func onDisk(_ file: String) -> String? {
    try? String(contentsOf: vault.appendingPathComponent(file), encoding: .utf8)
  }

  /// Opens this test's vault and `file` in editing, the caret at the end of its text; returns the
  /// text view the app mounted for it.
  @discardableResult
  private func edit(_ file: String) throws -> EditorTextView {
    core.dispatch(
      .vaultPicked(grant: try IosPlatform.grant(for: vault), name: vault.lastPathComponent))
    waitFor("the vault's tree") {
      core.store.sidebar.vaultName == vault.lastPathComponent
        && core.store.sidebar.rows.contains { $0.path == file }
    }
    core.dispatch(.fileOpened(path: file))
    waitFor("\(file) in reading") {
      if case .noteReading = core.store.document.body, core.store.document.path == file {
        return true
      }
      return false
    }
    core.dispatch(.command(id: .noteEdit))
    waitFor("the editor on screen") {
      core.editor?.view?.window != nil && core.editor?.view?.isFirstResponder == true
    }
    let view = try XCTUnwrap(core.editor?.view)
    view.selectedRange = NSRange(location: view.textStorage.length, length: 0)
    return view
  }

  private func session() throws -> EditorSession { try XCTUnwrap(core.editor?.session) }

  /// Whether the core still has the note in editing.
  private var editing: Bool {
    if case .noteEditing = core.store.document.body { return true }
    return false
  }

  /// An action sent in the same main-thread turn as an edit acts on the edited text: the store's
  /// dispatch has the text view report first. The edit here goes to the text storage, which
  /// tells the delegate nothing (as an edit UIKit reports later would): only the choke point
  /// reaches the session before the action saves.
  func testAnActionRightAfterAnEditSavesTheEdit() throws {
    let leaves: [(String, () -> Void)] = [
      ("Read", { Core.shared.dispatch(.command(id: .noteRead)) }),
      ("✓", { Core.shared.dispatch(.editorKeyboardDone) }),
      ("another note", { Core.shared.dispatch(.fileOpened(path: "Other.md")) }),
      ("a pause", { Core.shared.dispatch(.appPaused) }),
    ]
    for (name, leave) in leaves {
      // A vault of its own for each case.
      vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
      try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
      defer { try? FileManager.default.removeItem(at: vault) }
      try write("List.md", "- eggs")
      try write("Other.md", "other")
      let view = try edit("List.md")
      view.textStorage.replaceCharacters(
        in: NSRange(location: view.textStorage.length, length: 0), with: " and milk")
      leave()
      waitFor("\(name) saves the edit") { onDisk("List.md") == "- eggs and milk" }
      core.dispatch(.appResumed)
      if editing { core.dispatch(.editorKeyboardDone) }
      waitFor("out of editing after \(name)") { !editing }
    }
  }

  /// Typing reaches the session as it happens, and a typed edit followed by Read in the same turn
  /// is saved.
  func testTypedTextIsReportedAndSavedOnRead() throws {
    try write("List.md", "- eggs")
    let view = try edit("List.md")
    view.insertText(" and milk")
    XCTAssertEqual(try session().text(), "- eggs and milk")
    XCTAssertEqual(try session().selection(), TextRange(start: 15, end: 15))
    core.dispatch(.command(id: .noteRead))
    waitFor("saved") { onDisk("List.md") == "- eggs and milk" }
  }

  /// Pinyin: the input method's marked text is reported as composing, Return over it is the input
  /// method's (no plan), its commit is a normal change, and a bar key commits it first.
  func testPinyinCompositionIsReportedAndCommittedBeforeACommand() throws {
    try write("List.md", "- eggs")
    let view = try edit("List.md")
    let link = try XCTUnwrap(core.editor)
    view.setMarkedText("bijiben", selectedRange: NSRange(location: 7, length: 0))
    XCTAssertNotNil(view.markedTextRange)
    XCTAssertEqual(try session().text(), "- eggsbijiben")
    // Over marked text the core plans nothing: the input method takes Return.
    XCTAssertNil(link.planReturn())
    // The candidate is chosen: the marked text becomes 笔记本.
    view.insertText("笔记本")
    XCTAssertNil(view.markedTextRange)
    XCTAssertEqual(try session().text(), "- eggs笔记本")
    // Now Return continues the list.
    let plan = try XCTUnwrap(link.planReturn())
    link.apply(plan)
    XCTAssertEqual(view.text, "- eggs笔记本\n- ")
    // A bar key while composing: the composition is committed, then the plan applies to it.
    view.setMarkedText("ma", selectedRange: NSRange(location: 2, length: 0))
    link.command(.editorBold)
    XCTAssertNil(view.markedTextRange)
    // The caret ends the committed word: Bold puts its markers there (the core's rule).
    XCTAssertEqual(view.text, "- eggs笔记本\n- ma****")
    XCTAssertEqual(try session().text(), view.text)
    core.dispatch(.command(id: .noteRead))
    waitFor("saved") { onDisk("List.md") == "- eggs笔记本\n- ma****" }
  }

  /// Dictation: UIKit inserts a placeholder while it listens, removes it, then replaces a range
  /// with the recognised text (simulated: the simulator has no recognizer to drive from a test).
  func testDictationReplacingARangeIsReported() throws {
    try write("List.md", "- eggs and bread")
    let view = try edit("List.md")
    let placeholder = view.insertDictationResultPlaceholder
    view.removeDictationResultPlaceholder(placeholder, willInsertResult: true)
    let start = try XCTUnwrap(view.position(from: view.beginningOfDocument, offset: 11))
    let range = try XCTUnwrap(view.textRange(from: start, to: view.endOfDocument))
    view.replace(range, withText: "milk")
    XCTAssertEqual(view.text, "- eggs and milk")
    XCTAssertEqual(try session().text(), "- eggs and milk")
    core.dispatch(.command(id: .noteRead))
    waitFor("saved") { onDisk("List.md") == "- eggs and milk" }
  }

  /// Each bar key is one native undo step; Undo and Redo are the text view's own undo manager.
  func testACommandIsOneUndoStep() throws {
    try write("List.md", "word")
    let view = try edit("List.md")
    let link = try XCTUnwrap(core.editor)
    view.selectedRange = NSRange(location: 0, length: 4)
    // Each bar key is a tap of its own: UIKit groups the undo steps of one event.
    func tap(_ id: CommandId) {
      RunLoop.main.run(until: Date().addingTimeInterval(0.05))
      link.command(id)
    }
    tap(.editorBold)
    XCTAssertEqual(view.text, "**word**")
    XCTAssertEqual(view.selectedRange, NSRange(location: 2, length: 4))
    tap(.editorHeading)
    XCTAssertEqual(view.text, "# **word**")
    waitFor("Undo enabled in the bar") {
      core.store.keyboard.bar.items.first { $0.command == .editorUndo }?.enabled == true
    }
    tap(.editorUndo)
    XCTAssertEqual(view.text, "**word**")
    tap(.editorUndo)
    XCTAssertEqual(view.text, "word")
    XCTAssertEqual(try session().text(), "word")
    waitFor("Redo enabled in the bar") {
      core.store.keyboard.bar.items.first { $0.command == .editorRedo }?.enabled == true
    }
    tap(.editorRedo)
    XCTAssertEqual(view.text, "**word**")
    XCTAssertEqual(try session().text(), "**word**")
  }

  /// A text view made again for the same session (a scene restored, a view rebuilt) loads the
  /// session's live text and selection, not the text editing started with.
  func testARecreatedViewLoadsTheSessionsText() throws {
    try write("List.md", "- eggs")
    let view = try edit("List.md")
    view.insertText(" and milk")
    view.selectedRange = NSRange(location: 2, length: 4)
    guard case .noteEditing(let start) = core.store.document.body else {
      return XCTFail("not editing")
    }
    XCTAssertEqual(start.text, "- eggs")
    let host = UIHostingController(rootView: NoteSourceEditor(start: start, anchorY: nil))
    let window = UIWindow(windowScene: try XCTUnwrap(view.window?.windowScene))
    window.rootViewController = host
    window.isHidden = false
    defer {
      window.isHidden = true
      core.editor = view.link
    }
    waitFor("the second view") { core.editor?.view !== view && core.editor?.view != nil }
    let again = try XCTUnwrap(core.editor?.view)
    XCTAssertEqual(again.text, "- eggs and milk")
    XCTAssertEqual(again.selectedRange, NSRange(location: 2, length: 4))
  }

  /// The tint is the core's: markup muted, strong text bold, a tag in the accent.
  func testTheCoresStylesArePainted() throws {
    try write("List.md", "Some **bold** #tag")
    let view = try edit("List.md")
    func font(at index: Int) -> UIFont? {
      view.textStorage.attribute(.font, at: index, effectiveRange: nil) as? UIFont
    }
    waitFor("bold painted") {
      font(at: 7)?.fontDescriptor.symbolicTraits.contains(.traitBold) == true
    }
    func color(_ index: Int) -> UIColor? {
      view.textStorage.attribute(.foregroundColor, at: index, effectiveRange: nil) as? UIColor
    }
    let traits = view.traitCollection
    XCTAssertEqual(
      color(5)?.resolvedColor(with: traits),
      EditorStyleRole.markup.color(text: .label).resolvedColor(with: traits))
    XCTAssertEqual(
      color(15)?.resolvedColor(with: traits),
      EditorStyleRole.tag.color(text: .label).resolvedColor(with: traits))
    XCTAssertEqual(font(at: 0)?.fontDescriptor.symbolicTraits.contains(.traitBold), false)
    // Typed text is tinted again once the core has its styles.
    view.insertText(" **more**")
    waitFor("the new run painted") {
      font(at: 23)?.fontDescriptor.symbolicTraits.contains(.traitBold) == true
    }
  }

  /// The typing budget (architecture §2.7): the core's `text_changed` on a 20 000-character note,
  /// one character at a time. Logged as `DatalithBudget`.
  func testTypingBudgetOnALongNote() throws {
    let line = "Paragraph with some **bold** text and a [[link]] to keep the tint busy.\n"
    var text = ""
    while text.utf16.count < 20_000 { text += line }
    try write("Long.md", text)
    let view = try edit("Long.md")
    var times: [UInt64] = []
    EditorLink.onTextReport = { length, nanos in if length >= 20_000 { times.append(nanos) } }
    defer { EditorLink.onTextReport = nil }
    view.selectedRange = NSRange(location: 10_000, length: 0)
    for character in "the quick brown fox jumps over the lazy dog, again and again " {
      view.insertText(String(character))
      RunLoop.main.run(until: Date().addingTimeInterval(0.005))
    }
    XCTAssertGreaterThanOrEqual(times.count, 60)
    let sorted = times.sorted()
    func ms(_ nanos: UInt64) -> String { String(format: "%.3f ms", Double(nanos) / 1e6) }
    let p50 = sorted[sorted.count / 2]
    let p95 = sorted[min(sorted.count - 1, sorted.count * 95 / 100)]
    print(
      "DatalithBudget text_changed \(view.textStorage.length) chars, \(sorted.count) reports: "
        + "p50 \(ms(p50)) p95 \(ms(p95)) max \(ms(sorted.last ?? 0))")
    XCTAssertEqual(try session().text(), view.text)
  }
}
