import SwiftUI
import XCTest

@testable import Datalith

/// The long presses VoiceOver reaches by name (third review, item 6): a tree row's "Actions" and
/// New note's "Other new items" are custom actions of the sidebar the core gives, and using one
/// opens the sheet a long press opens. XCUITest cannot read custom actions, so this runs in the
/// app, on the real core.
@MainActor
final class AccessibilityActionTests: XCTestCase {
  private var window: UIWindow?

  /// SwiftUI builds its accessibility elements only while an assistive technology runs: switch
  /// it on for this process, as VoiceOver would (test-only, through libAccessibility).
  override class func setUp() {
    super.setUp()
    guard let lib = dlopen("/usr/lib/libAccessibility.dylib", RTLD_NOW) else { return }
    typealias Set = @convention(c) (Bool) -> Void
    if let symbol = dlsym(lib, "_AXSApplicationAccessibilitySetEnabled") {
      unsafeBitCast(symbol, to: Set.self)(true)
    }
  }

  override func tearDown() {
    window?.isHidden = true
    window = nil
    Core.shared.dispatch(.sheetDismissed)
    super.tearDown()
  }

  private func waitFor(_ what: String, _ condition: () -> Bool) {
    let until = Date().addingTimeInterval(15)
    while !condition() {
      XCTAssertLessThan(Date(), until, what)
      if Date() >= until { return }
      RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }
  }

  /// Every accessibility element under `root`, as VoiceOver walks them.
  private func elements(_ root: NSObject) -> [NSObject] {
    var found: [NSObject] = []
    var children: [NSObject] = (root.accessibilityElements as? [NSObject]) ?? []
    if children.isEmpty {
      let count = root.accessibilityElementCount()
      if count != NSNotFound, count > 0 {
        children = (0..<count).compactMap { root.accessibilityElement(at: $0) as? NSObject }
      }
    }
    for child in children {
      found.append(child)
      found += elements(child)
    }
    if let view = root as? UIView { for sub in view.subviews { found += elements(sub) } }
    return found
  }

  private func element(_ id: String, in root: UIView) -> NSObject? {
    // SwiftUI's nodes answer the identifier by key, not through UIAccessibilityIdentification.
    elements(root).first { $0.value(forKey: "accessibilityIdentifier") as? String == id }
      // A UIKit toolbar's buttons sit inside its own hosted content, out of the walk above.
      ?? view(id, in: root)
  }

  private func view(_ id: String, in root: UIView) -> UIView? {
    if root.accessibilityIdentifier == id { return root }
    return root.subviews.lazy.compactMap { self.view(id, in: $0) }.first
  }

  private func use(_ action: UIAccessibilityCustomAction) {
    if let handler = action.actionHandler {
      _ = handler(action)
    } else if let target = action.target as? NSObject {
      _ = target.perform(action.selector, with: action)
    }
  }

  func testRowAndNewNoteNameTheirLongPressAndOpenItsSheet() throws {
    let core = Core.shared
    core.dispatch(.parityShow(step: "sidebar"))
    waitFor("the walk copy's sidebar") {
      core.store.sidebar.readOnly == nil && core.store.sidebar.rows.contains { $0.path == "Welcome.md" }
        && core.store.sidebar.toolbar.items.contains { $0.key == "file.new_note" && $0.enabled }
    }
    core.dispatch(.sheetDismissed)
    var sent: [Action] = []
    let host = UIHostingController(
      rootView: ScreenHost(
        screen: .sidebar,
        content: .sidebar(core.store.sidebar, opening: false, allowsTap: { true }),
        dispatch: { sent.append($0) }))
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.rootViewController = host
    window.makeKeyAndVisible()
    self.window = window
    host.view.layoutIfNeeded()

    var row: NSObject?
    waitFor("the Welcome.md row") {
      row = element("Welcome.md", in: host.view)
      return row != nil
    }
    let rowActions = try XCTUnwrap(row?.accessibilityCustomActions)
    XCTAssertEqual(rowActions.map(\.name), [core.store.sidebar.rowLongPress])
    XCTAssertEqual(core.store.sidebar.rowLongPress, "Actions")
    use(rowActions[0])
    XCTAssertEqual(sent, [.rowLongPressed(path: "Welcome.md")])
    core.dispatch(sent[0])
    waitFor("the row's file actions") {
      if case .actions(_, _, let actions) = core.store.shell.sheet { return actions.surface == .fileActions }
      return false
    }
    core.dispatch(.sheetDismissed)

    sent = []
    // The sidebar's toolbar is UIKit's: its buttons join the hierarchy once it lays out.
    var button: NSObject?
    waitFor("the New note button") {
      host.view.layoutIfNeeded()
      button = element("file.new_note", in: host.view)
      return button != nil
    }
    let newNote = try XCTUnwrap(button)
    let noteActions = try XCTUnwrap(newNote.accessibilityCustomActions)
    XCTAssertEqual(noteActions.map(\.name), ["Other new items"])
    use(noteActions[0])
    XCTAssertEqual(sent, [.commandLongPressed(id: .fileNewNote)])
    core.dispatch(sent[0])
    waitFor("the other new items") {
      if case .actions(_, _, let actions) = core.store.shell.sheet { return actions.surface == .newItem }
      return false
    }
    // An item without a long press names none.
    let folder = try XCTUnwrap(element("file.new_folder", in: host.view))
    XCTAssertTrue(folder.accessibilityCustomActions?.isEmpty ?? true)
  }
}

/// What VoiceOver offers in reading (S2I): two taps as "Edit here", one tap on an image of the
/// vault as "Open image", a task's checkbox as a toggle; names from the core's view.
@MainActor
final class ReaderAccessibilityTests: XCTestCase {
  private var window: UIWindow?

  override func tearDown() {
    window?.isHidden = true
    window = nil
    super.tearDown()
  }

  private func reader(editAction: String?) -> ReaderView {
    func span(_ text: String, _ role: SpanRole, _ start: UInt32, file: String? = nil) -> ReaderSpan {
      ReaderSpan(
        text: text, role: role, bold: false, italic: false, code: false, strikethrough: false,
        sourceStart: start, sourceEnd: start + UInt32(text.utf16.count), row: 0, column: 0, file: file)
    }
    return ReaderView(
      properties: [], propertiesError: nil, propertiesSource: nil,
      blocks: [
        ReaderBlock(
          id: 0, kind: .paragraph, level: 0, quoteDepth: 0, number: nil, task: nil,
          spans: [span("Plain words", .text, 0)], sourceStart: 0, sourceEnd: 11),
        ReaderBlock(
          id: 1, kind: .listItem, level: 0, quoteDepth: 0, number: nil, task: false,
          spans: [span("First task", .text, 19)], sourceStart: 13, sourceEnd: 29),
        ReaderBlock(
          id: 2, kind: .image, level: 0, quoteDepth: 0, number: nil, task: nil,
          spans: [span("Deep work", .image, 31, file: "cover.png")], sourceStart: 31,
          sourceEnd: 56),
      ],
      placeholder: nil, tasksEnabled: editAction != nil, editAction: editAction,
      imageAction: "Open image")
  }

  private func host(_ reader: ReaderView, dispatch: @escaping (Action) -> Void) -> ReaderTextView? {
    let view = DocumentView(
      visit: 1, path: "Reader.md", title: "Reader", caption: nil, readOnly: nil,
      body: .noteReading(reader: reader), restore: nil)
    let frame = DocumentFrame(
      loadImage: { _ in nil }, position: { _ in nil }, report: { _, _ in }, anchor: { _ in },
      anchorY: nil, todoFocus: TodoFocus(), touchMoved: { false },
      cover: { _ in nil }, graph: { _ in AnyView(EmptyView()) }, image: { AnyView(EmptyView()) })
    let host = UIHostingController(
      rootView: NoteReader(view: view, reader: reader, frame: frame, dispatch: dispatch))
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.rootViewController = host
    window.makeKeyAndVisible()
    self.window = window
    let until = Date().addingTimeInterval(5)
    while Date() < until {
      host.view.layoutIfNeeded()
      if let text = find(host.view), text.attributedText.length > 0 { return text }
      RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }
    return nil
  }

  private func find(_ view: UIView) -> ReaderTextView? {
    if let text = view as? ReaderTextView { return text }
    return view.subviews.lazy.compactMap { self.find($0) }.first
  }

  func testReadingNamesEditHereOpenImageAndTheCheckbox() throws {
    var sent: [Action] = []
    let text = try XCTUnwrap(host(reader(editAction: "Edit here")) { sent.append($0) })
    let edit = try XCTUnwrap(text.accessibilityCustomActions)
    XCTAssertEqual(edit.map(\.name), ["Edit here"])
    _ = edit[0].actionHandler?(edit[0])
    XCTAssertEqual(sent, [.readerTapped(block: 0, span: 0, sourceOffset: 0, count: 2)])

    sent = []
    let image = try XCTUnwrap(text.subviews.first { $0.accessibilityLabel == "Deep work" })
    XCTAssertTrue(image.accessibilityTraits.contains(.image))
    let open = try XCTUnwrap(image.accessibilityCustomActions)
    XCTAssertEqual(open.map(\.name), ["Open image"])
    _ = open[0].actionHandler?(open[0])
    XCTAssertEqual(sent, [.readerTapped(block: 2, span: 0, sourceOffset: 31, count: 1)])

    sent = []
    let box = try XCTUnwrap(text.subviews.first { $0.accessibilityLabel == "First task" })
    XCTAssertTrue(box.accessibilityTraits.contains(.toggleButton))
    XCTAssertEqual(box.accessibilityValue, "0")
    XCTAssertTrue(box.accessibilityActivate())
    XCTAssertEqual(sent, [.readerCheckboxTapped(block: 1)])
  }

  /// A read-only vault never edits: no "Edit here", and the checkbox is inert.
  func testReadOnlyReadingOffersNoEditing() throws {
    var sent: [Action] = []
    let text = try XCTUnwrap(host(reader(editAction: nil)) { sent.append($0) })
    XCTAssertTrue(text.accessibilityCustomActions?.isEmpty ?? true)
    let box = try XCTUnwrap(text.subviews.first { $0.accessibilityLabel == "First task" })
    XCTAssertTrue(box.accessibilityTraits.contains(.notEnabled))
    XCTAssertFalse(box.accessibilityActivate())
    XCTAssertEqual(sent, [])
  }
}
