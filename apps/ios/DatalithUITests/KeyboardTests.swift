#if targetEnvironment(simulator)
import CryptoKit
import XCTest

final class KeyboardTests: XCTestCase {
  private let app = XCUIApplication()

  private func open(_ name: String, action: String) throws -> URL {
    continueAfterFailure = false
    let id = UUID().uuidString
    let root = URL.temporaryDirectory.appending(path: id, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    let file = root.appending(path: name)
    try Data((name.hasSuffix(".md") ? "Une petite note.\n\n" : "").utf8).write(to: file)
    addTeardownBlock { [app] in
      app.terminate()
      try FileManager.default.removeItem(at: root)
    }
    let recent = ["id": id, "name": id, "location": root.path,
                  "bookmark": try root.bookmarkData().base64EncodedString()]
    let data = try JSONEncoder().encode([recent]).map { String(format: "%02x", $0) }.joined()
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, action == "Create" ? "absent" : name]
    if action == "Create" { app.launchArguments += ["-showFiles", "YES"] }
    app.launch()
    let button = app.buttons[action].firstMatch
    XCTAssertTrue(button.waitForExistence(timeout: 20))
    button.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
    return file
  }

  private func tap(_ text: String) {
    for letter in text {
      let key = letter == " " ? "space" : letter == "\n" ? "Return" : String(letter)
      app.keyboards.firstMatch.descendants(matching: .any)
        .matching(NSPredicate(format: "identifier ==[c] %@ OR label ==[c] %@", key, key)).firstMatch.tap()
    }
  }

  private func check(_ file: URL, _ expected: String) throws {
    let written = NSPredicate { _, _ in (try? String(contentsOf: file, encoding: .utf8)) == expected }
    let saved = XCTNSPredicateExpectation(predicate: written, object: nil)
    _ = XCTWaiter.wait(for: [saved], timeout: 10)
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), expected)
  }

  private func rapidTap(_ text: String, returnKey: String = "next:") throws {
    var keys: [String: CGPoint] = [:]
    func collect(_ item: XCUIElementSnapshot) {
      if item.elementType == .key || item.elementType == .button {
        let point = CGPoint(x: item.frame.midX, y: item.frame.midY)
        keys[item.label.lowercased()] = point
        keys[item.identifier.lowercased()] = point
      }
      item.children.forEach(collect)
    }
    let keyboard = app.keyboards.firstMatch
    collect(try keyboard.snapshot())
    let orientation = keyboard.interfaceOrientation
    let size = app.windows.firstMatch.frame.size
    let event = try XCTUnwrap(XCSynthesizedEventRecord(
      name: "Typing", displayID: UInt(keyboard.displayID), interfaceOrientation: orientation))
    for (index, letter) in text.enumerated() {
      let key = letter == " " ? "space" : letter == "\n" ? returnKey : String(letter)
      let center = try XCTUnwrap(keys[key], "Missing key \(key)")
      // Event paths use portrait coordinates on the display hosting the keyboard.
      let point = switch UIInterfaceOrientation(rawValue: orientation) {
      case .landscapeLeft: CGPoint(x: center.y, y: size.width - center.x)
      case .landscapeRight: CGPoint(x: size.height - center.y, y: center.x)
      case .portraitUpsideDown: CGPoint(x: size.width - center.x, y: size.height - center.y)
      default: center
      }
      let offset = Double(index) * 0.08
      let touch = try XCTUnwrap(XCPointerEventPath(forTouchAt: point, offset: offset))
      touch.liftUp(atOffset: offset + 0.048)
      event.add(touch)
    }
    let sent = expectation(description: "All keys sent")
    let driver = try XCTUnwrap(XCUIDevice.shared.eventSynthesizer() as? NSObject)
    driver.synthesizeEvent(event) { success, error in
      XCTAssertTrue(success, error?.localizedDescription ?? "Typing failed")
      sent.fulfill()
    }
    wait(for: [sent], timeout: 20)
  }

  func testBodyImmediatelyAfterTitle() throws {
    let root = try open("seed.md", action: "Create").deletingLastPathComponent()
    let sentence = "le chat noir dort sur la table du petit jardin"
    try rapidTap(sentence + "\n" + sentence)
    let expected = "Le chat noir dort sur la table du petit jardin"
    try check(root.appending(path: expected + ".md"), expected)
    XCTAssertTrue(app.keyboards.firstMatch.exists)
  }

  // iOS can suppress a completion after a rejection. Require a real inline suffix.
  private func showPrediction(_ view: XCUIElement) throws -> (typed: String, proposed: String) {
    let prompts = [
      "Bonne continuat", "Joyeux anniversa", "Bonne journ", "Merci beauc",
      "Probableme", "Malheureuseme", "Exacteme", "Exceptionne", "Absolume",
      "Normaleme", "Incroya", "Parfaiteme", "Formida", "Actuelleme", "Naturelleme",
      "Justeme", "Finaleme", "Extraordina", "Fantasti", "Je suis content de te voir aujourd",
    ]
    for start in prompts.shuffled() {
      let typed = try XCTUnwrap(view.value as? String) + start
      try rapidTap(start.lowercased())
      let visible = NSPredicate { _, _ in
        guard let value = view.value as? String else { return false }
        return value.hasPrefix(typed) && value != typed
      }
      let prediction = XCTNSPredicateExpectation(predicate: visible, object: nil)
      if XCTWaiter.wait(for: [prediction], timeout: 1.5) == .completed {
        let proposed = try XCTUnwrap(view.value as? String)
        print("PREDICTION", start, "→", proposed.dropFirst(typed.count - start.count))
        XCTAssertTrue(proposed.hasPrefix(typed) && proposed != typed)
        return (typed, proposed)
      }
      XCTAssertEqual(view.value as? String, typed)
      tap("\n")
    }
    throw NSError(domain: "No inline prediction from French keyboard", code: 1)
  }

  func testStopWithVisiblePrediction() throws {
    let file = try open("note.md", action: "Edit")
    let view = app.textViews.firstMatch
    view.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
    var typed = ""
    var proposed = ""
    let id = file.deletingLastPathComponent().lastPathComponent
    let digest = SHA256.hash(data: Data((id + "\0note.md").utf8))
    let name = digest.map { String(format: "%02x", $0) }.joined() + ".draft"
    let containers = try FileManager.default.contentsOfDirectory(
      at: URL.homeDirectory.deletingLastPathComponent(), includingPropertiesForKeys: nil)
    var error: NSError?
    // Hold the writer so the real checkpoint cannot be removed before we read it.
    NSFileCoordinator().coordinate(readingItemAt: file, options: [], error: &error) { _ in
      do {
        (typed, proposed) = try showPrediction(view)
        let draft = try XCTUnwrap(containers.lazy.map {
          $0.appending(path: "Library/Application Support/" + name)
        }.first { FileManager.default.fileExists(atPath: $0.path) })
        let json = try JSONSerialization.jsonObject(with: Data(contentsOf: draft)) as? [String: String]
        XCTAssertEqual(json?["value"], typed)
        XCTAssertFalse(json?.values.contains(proposed) == true)
      } catch { XCTFail(String(describing: error)) }
    }
    XCTAssertNil(error)
    try check(file, typed)
    XCTAssertEqual(view.value as? String, proposed)
    app.terminate()
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), typed)
  }

  func testNoteStopsAtLastKey() throws {
    let file = try open("note.md", action: "Edit")
    app.textViews.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
    tap("bonne journ")
    let expected = "Une petite note.\n\nBonne journ"
    try check(file, expected)
    // An inline completion can arrive after the typed text has already been saved.
    let changed = NSPredicate { _, _ in (try? String(contentsOf: file, encoding: .utf8)) != expected }
    let prediction = XCTNSPredicateExpectation(predicate: changed, object: nil)
    prediction.isInverted = true
    wait(for: [prediction], timeout: 2)
    XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), expected)
  }

  func testThreeRapidTasksWithoutRefocusing() throws {
    let file = try open("list.todotxt", action: "Add")
    try rapidTap("pain\nlait\nbeurre\n", returnKey: "return")
    try check(file, "Pain\nLait\nBeurre\n")
    XCTAssertTrue(app.keyboards.firstMatch.exists)
  }

  func testTwoTasksWithoutRefocusing() throws {
    let file = try open("list.todotxt", action: "Add")
    tap("chat\ntable\n")
    try check(file, "Chat\nTable\n")
  }
}
#endif

#if targetEnvironment(simulator)
extension KeyboardTests {
  func testFormatWhileCorrectingAndPredicting() throws {
    let file = try open("note.md", action: "Edit")
    let view = app.textViews.firstMatch
    view.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
    let heading = app.buttons["Heading"].firstMatch
    let bold = app.buttons["Bold"].firstMatch
    let format = app.buttons["Format"].firstMatch
    for prediction in [false, true] {
      let typed: String
      if prediction {
        typed = try showPrediction(view).typed
      } else {
        typed = try XCTUnwrap(view.value as? String) + "Bonjoru"
        try rapidTap("bonjoru")
      }
      heading.tap()
      bold.tap()
      format.tap()
      app.buttons["Heading 2"].firstMatch.tap()
      let screen = try XCTUnwrap(view.value as? String)
      let line = try XCTUnwrap(typed.split(separator: "\n").last)
      let prefix = String(typed.dropLast(line.count)) + "## "
      if prediction {
        XCTAssertEqual(screen, prefix + line + "****")
      } else {
        // French autocorrection can commit on the toolbar tap.
        XCTAssertTrue([prefix + "Bonjour****", prefix + line + "****"].contains(screen), screen)
      }
      try check(file, screen)
      XCTAssertEqual(try Data(contentsOf: file), Data(screen.utf8))
      print("FORMAT", prediction ? "prediction" : "correction", screen.debugDescription)
      if !prediction {
        app.buttons["Show keyboard"].firstMatch.tap()
        view.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
        tap("\n")
      }
    }
  }

  private func formatPrediction(_ name: String, prefix: String = "", suffix: String = "") throws {
    let file = try open("note.md", action: "Edit")
    let view = app.textViews.firstMatch
    view.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap()
    let typed = try showPrediction(view).typed
    let line = try XCTUnwrap(typed.split(separator: "\n").last)
    let expected = String(typed.dropLast(line.count)) + prefix + line + suffix
    app.buttons[name].firstMatch.tap()
    if name == "Format" { app.buttons["Heading 2"].firstMatch.tap() }
    XCTAssertEqual(view.value as? String, expected)
    try check(file, expected)
    XCTAssertEqual(try Data(contentsOf: file), Data(expected.utf8))
    app.buttons["Undo"].firstMatch.tap()
    XCTAssertEqual(view.value as? String, typed)
    try check(file, typed)
    if name == "Format" { app.buttons["Show keyboard"].firstMatch.tap() }
    tap("x")
    let continued = try XCTUnwrap(view.value as? String)
    XCTAssertEqual(continued.count, typed.count + 1)
    XCTAssertTrue(continued.indices.contains { i in
      continued[i].lowercased() == "x" && continued[..<i] + continued[continued.index(after: i)...] == typed
    })
    try check(file, continued)
    XCTAssertEqual(try Data(contentsOf: file), Data(continued.utf8))
  }

  func testHeadingWithPrediction() throws { try formatPrediction("Heading", prefix: "# ") }
  func testBoldWithPrediction() throws { try formatPrediction("Bold", suffix: "****") }
  func testTaskWithPrediction() throws { try formatPrediction("Add a task", prefix: "- [ ] ") }
  func testPanelWithPrediction() throws { try formatPrediction("Format", prefix: "## ") }

  func testTaskDraftAcrossTerminationAndExternalVaultSwitch() throws {
    let list = try open("list.todotxt", action: "Add")
    let first = list.deletingLastPathComponent()
    let second = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: second, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: second) }
    try Data("Another vault".utf8).write(to: second.appending(component: "Other.md"))
    try rapidTap("ticket")
    XCTAssertEqual(app.textFields.firstMatch.value as? String, "Ticket")
    app.terminate()
    let recents = try [first, second].map { root in
      ["id": root.lastPathComponent, "name": root.lastPathComponent, "location": root.path,
       "bookmark": try root.bookmarkData().base64EncodedString()]
    }
    let data = try JSONEncoder().encode(recents).map { String(format: "%02x", $0) }.joined()
    let id = second.lastPathComponent
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, "Other.md", "-showFiles", "NO"]
    app.launch()
    XCTAssertTrue(app.staticTexts["Another vault"].waitForExistence(timeout: 10))
    app.open(try XCTUnwrap(URL(string: "datalith://open?vault=\(first.lastPathComponent)&path=list.todotxt")))
    let confirm = app.alerts.buttons["Open Datalith link"].firstMatch
    XCTAssertTrue(confirm.waitForExistence(timeout: 5))
    confirm.tap()
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 10))
    XCTAssertEqual(field.value as? String, "Ticket")
    XCTAssertEqual(try Data(contentsOf: list), Data())
    app.buttons["Add"].firstMatch.tap()
    try check(list, "Ticket\n")
  }
}
#endif

#if targetEnvironment(simulator)
extension KeyboardTests {
  func testBoldAfterLengthChangingCorrection() throws {
    let file = try open("note.md", action: "Edit")
    let view = app.textViews.firstMatch
    try rapidTap("bonjouur ")
    let corrected = try XCTUnwrap(view.value as? String)
    print("CORRECTION bonjouur →", corrected.debugDescription)
    XCTAssertEqual(corrected, "Bonjour Une petite note.\n\n")
    view.coordinate(withNormalizedOffset: .zero).withOffset(.init(dx: 30, dy: 16)).doubleTap()
    app.buttons["Bold"].firstMatch.tap()
    let expected = "**Bonjour** Une petite note.\n\n"
    XCTAssertEqual(view.value as? String, expected)
    try check(file, expected)
  }
}
#endif

#if targetEnvironment(simulator)
extension KeyboardTests {
  private func undoAcrossPrediction(_ action: String? = nil) throws {
    let file = try open("note.md", action: "Edit")
    let view = app.textViews.firstMatch
    let original = try String(contentsOf: file, encoding: .utf8)
    let paragraph = try XCTUnwrap(original.split(separator: "\n").first)
    view.coordinate(withNormalizedOffset: .zero).withOffset(.init(dx: 245, dy: 16)).tap()
    view.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: paragraph.count))
    try check(file, "\n\n")
    view.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.8)).tap()
    let (typed, proposed) = try showPrediction(view)
    try check(file, typed)
    if let action { app.buttons[action].firstMatch.tap() }
    let formatted = action != nil && action != "Format"
    if formatted {
      let line = try XCTUnwrap(typed.split(separator: "\n").last)
      let prefix = action == "Heading" ? "# " : action == "Bold" ? "" : "- [ ] "
      let expected = String(typed.dropLast(line.count)) + prefix + line + (action == "Bold" ? "****" : "")
      try check(file, expected)
      app.buttons["Undo"].firstMatch.tap()
      try check(file, typed)
    }
    let undo = app.buttons["Undo"].firstMatch
    let redo = app.buttons["Redo"].firstMatch
    // Each unsuccessful prompt adds its own typing run and newline.
    var body = "\n\n"
    var states = [original, body]
    for (index, line) in typed.dropFirst(2).split(separator: "\n").enumerated() {
      if index > 0 {
        body += "\n"
        states.append(body)
      }
      body += line
      states.append(body)
    }
    XCTAssertEqual(body, typed)
    let backward = Array(states.dropLast().reversed())
    for (button, expected) in [(undo, backward), (redo, Array(states.dropFirst())), (undo, backward)] {
      for state in expected {
        XCTAssertTrue(button.isEnabled)
        button.tap()
        XCTAssertNotEqual(view.value as? String, proposed)
        try check(file, state)
      }
    }
  }

  func testUndoAfterInlinePrediction() throws { try undoAcrossPrediction() }
  func testUndoBeforeBoldWithPrediction() throws { try undoAcrossPrediction("Bold") }
  func testUndoBeforeHeadingWithPrediction() throws { try undoAcrossPrediction("Heading") }
  func testUndoBeforeTaskWithPrediction() throws { try undoAcrossPrediction("Add a task") }
  func testUndoBeforePanelWithPrediction() throws { try undoAcrossPrediction("Format") }
}
#endif

#if targetEnvironment(simulator)
extension KeyboardTests {
  func testHistoryThroughThreeFingerUndo() throws {
    let file = try open("note.md", action: "Edit")
    let original = try String(contentsOf: file, encoding: .utf8)
    app.buttons["Heading"].firstMatch.tap()
    try check(file, "# " + original)
    app.textViews.firstMatch.tap(withNumberOfTaps: 2, numberOfTouches: 3)
    try check(file, original)
    app.buttons["Redo"].firstMatch.tap()
    try check(file, "# " + original)
  }
}
#endif
