#if targetEnvironment(simulator)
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
    app.launchArguments = ["-recents", "<\(data)>", "-lastVault", id, "-lastFile:" + id, name]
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

  func testTwoTasksWithoutRefocusing() throws {
    let file = try open("list.todotxt", action: "Add")
    tap("chat\ntable\n")
    try check(file, "Chat\nTable\n")
  }
}
#endif
