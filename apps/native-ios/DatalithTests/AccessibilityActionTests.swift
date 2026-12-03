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
    let newNote = try XCTUnwrap(element("file.new_note", in: host.view))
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
