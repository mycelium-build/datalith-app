import XCTest

/// Journeys the S1 review walked on Android and found broken, checked on iOS through the running
/// app on the core: the same function in the same place on both apps.
@MainActor
final class JourneyTests: XCTestCase {
  private let app = XCUIApplication()

  private func vault(_ files: [String: String]) throws -> URL {
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
    for (name, text) in files {
      try text.write(to: vault.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }
    return vault
  }

  private func launch(_ vault: URL, _ document: String) {
    continueAfterFailure = false
    app.launchArguments = [
      "-DatalithVault", vault.path, "-DatalithDocument", document, "-defaultOpenMode", "reading",
    ]
    app.launch()
    addTeardownBlock { @MainActor in self.app.terminate() }
  }

  private func reveal() {
    if !app.buttons["settings.open"].isHittable { app.swipeOpenDrawer() }
    XCTAssertTrue(app.buttons["settings.open"].waitForExistence(timeout: 4))
  }

  private func open(link vault: String, _ path: String) throws {
    var link = try XCTUnwrap(URLComponents(string: "datalith://open"))
    link.queryItems = [URLQueryItem(name: "vault", value: vault), URLQueryItem(name: "path", value: path)]
    XCUIDevice.shared.system.open(try XCTUnwrap(link.url))
  }

  private var title: XCUIElement { app.staticTexts["documentTitle"] }

  /// Bug 1: a task's Undo dies with its vault.
  func testTaskUndoDiesWithItsVault() throws {
    let a = try vault(["Checklist.todotxt": "One\nTwo"])
    launch(a, "Checklist.todotxt")
    XCTAssertTrue(app.buttons["todo.row.0"].waitForExistence(timeout: 10))
    app.buttons["todo.row.0"].tap()
    app.buttons["Delete"].tap()
    XCTAssertTrue(app.buttons["Undo"].waitForExistence(timeout: 5))
    reveal()
    app.buttons["vault.switch"].tap()
    let documentation = app.buttons["vault.documentation"]
    // Earlier runs leave recent vaults above it: scroll to it.
    XCTAssertTrue(app.buttons["sheet.vaults.recent"].firstMatch.waitForExistence(timeout: 4))
    for _ in 0..<4 where !documentation.isHittable { app.collectionViews.firstMatch.swipeUp() }
    XCTAssertTrue(documentation.isHittable)
    documentation.tap()
    XCTAssertTrue(app.buttons["Undo"].waitForNonExistence(timeout: 3), "the Undo outlived its vault")
    XCTAssertEqual(
      try String(contentsOf: a.appendingPathComponent("Checklist.todotxt"), encoding: .utf8), "Two")
  }

  /// Bug 2: Back after renaming the file it leads to opens the renamed file.
  func testBackFollowsARename() throws {
    let folder = try vault(["A.md": "[[B|Open B]]", "B.md": "Bee"])
    launch(folder, "A.md")
    let reader = app.descendants(matching: .any)["note.reading"].firstMatch
    XCTAssertTrue(reader.waitForExistence(timeout: 10))
    reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 30, dy: 27)).tap()
    XCTAssertTrue(app.buttons["nav.back"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
    XCTAssertTrue(title.wait(for: \.label, toEqual: "B", timeout: 5))
    reveal()
    let row = app.buttons["A.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    row.press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    actions.buttons["file.rename"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 4))
    name.typeText("Hello\n")
    XCTAssertTrue(name.waitForNonExistence(timeout: 5))
    if app.buttons["closeSidebar"].exists { app.buttons["closeSidebar"].tap() } else { app.swipeLeft() }
    XCTAssertTrue(app.buttons["nav.back"].wait(for: \.isEnabled, toEqual: true, timeout: 5))
    app.buttons["nav.back"].tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Hello", timeout: 5))
  }

  /// Bug 3: a link to a vault that is not on the device offers Open folder…, which opens the
  /// folder picker; a link into the documentation opens it on its file, with a folder open.
  func testLinksOpenFromAnyScreenAndRecover() throws {
    let folder = try vault(["A.md": "Alpha"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    try open(link: "Lost", "Note.md")
    XCTAssertTrue(app.staticTexts["Vault Lost isn't open on this device"].waitForExistence(timeout: 5))
    let recover = app.buttons["Open folder…"]
    XCTAssertTrue(recover.waitForExistence(timeout: 3))
    recover.tap()
    XCTAssertTrue(recover.waitForNonExistence(timeout: 3))
    // The system folder picker.
    let picker = app.navigationBars.buttons["Cancel"]
    XCTAssertTrue(picker.waitForExistence(timeout: 10))
    picker.tap()
    try open(link: "Datalith Documentation", "formats/Markdown.md")
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Markdown", timeout: 10))
  }

  /// Third review, item 2: Open folder… pressed while a file sheet shows closes the sheet and
  /// shows the picker (it used to wait for a dismissal nobody asked for).
  func testOpenFolderFromAToastOverAFileSheetShowsThePicker() throws {
    let folder = try vault(["A.md": "Alpha"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    let row = app.buttons["A.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    row.press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    // The link comes while the sheet shows: its toast shows in the sheet.
    try open(link: "Lost", "Note.md")
    let recover = app.buttons["Open folder…"]
    XCTAssertTrue(recover.waitForExistence(timeout: 3))
    XCTAssertTrue(recover.isHittable)
    recover.tap()
    XCTAssertTrue(actions.waitForNonExistence(timeout: 5), "the file sheet stayed")
    let picker = app.navigationBars.buttons["Cancel"]
    XCTAssertTrue(picker.waitForExistence(timeout: 10), "the folder picker never showed")
    picker.tap()
  }

  /// Third review, item 3: a finger held on Undo's toast stops its clock (8 s); letting go
  /// restarts it.
  func testHoldingAToastKeepsItsUndo() throws {
    let folder = try vault(["A.md": "Alpha", "B.md": "Bee"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    let row = app.buttons["B.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    row.press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    actions.buttons["file.delete"].tap()
    let text = app.staticTexts["Deleted B.md"]
    XCTAssertTrue(text.waitForExistence(timeout: 5))
    text.press(forDuration: 10)
    XCTAssertTrue(app.buttons["Undo"].exists, "the toast expired under the finger")
    XCTAssertTrue(app.buttons["Undo"].waitForNonExistence(timeout: 12), "it never resumed")
  }

  /// Third review, item 4: two delete toasts never cover the next file sheet's actions.
  func testToastsLeaveTheSheetActionsReachable() throws {
    // XCUITest needs about the toasts' 8 s to delete two files and open a third sheet: a run
    // where the first toast ended before the check starts again on new files.
    var files = ["A.md": "Alpha"]
    for attempt in 0..<3 { for name in ["B", "C", "D"] { files["\(name)\(attempt).md"] = name } }
    let folder = try vault(files)
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    func flat(_ node: XCUIElementSnapshot) -> [XCUIElementSnapshot] { [node] + node.children.flatMap(flat) }
    for attempt in 0..<3 {
      let (b, c, d) = ("B\(attempt).md", "C\(attempt).md", "D\(attempt).md")
      for file in [b, c, d] {
        let row = app.buttons[file]
        XCTAssertTrue(row.waitForExistence(timeout: 4))
        row.press(forDuration: 0.6)
        XCTAssertTrue(actions.waitForExistence(timeout: 5))
        if file == d { break }
        actions.buttons["file.delete"].tap()
      }
      // One snapshot, read at once.
      let nodes = flat(try app.snapshot())
      let texts = nodes.filter { $0.elementType == .staticText && $0.label.hasPrefix("Deleted ") }
      guard texts.map(\.label) == ["Deleted " + b, "Deleted " + c] else {
        XCTAssertLessThan(attempt, 2, "two toasts never showed with the sheet")
        // The sheet dragged down from its top edge, the whole way: it goes.
        actions.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.01))
          .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.99)))
        XCTAssertTrue(actions.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Deleted " + c].waitForNonExistence(timeout: 10))
        continue
      }
      let toasts = nodes.filter { $0.identifier == "toast" || $0.identifier == "toast.action" }.map(\.frame)
      let deleteFrame = try XCTUnwrap(nodes.first { $0.identifier == "file.delete" }).frame
      let capture = XCTAttachment(screenshot: app.screenshot())
      capture.name = "sheet-under-two-toasts"
      capture.lifetime = .keepAlways
      add(capture)
      for frame in toasts + texts.map(\.frame) {
        XCTAssertFalse(frame.intersects(deleteFrame), "a toast covers Delete")
      }
      let delete = actions.buttons["file.delete"]
      XCTAssertTrue(delete.isHittable)
      delete.tap()
      XCTAssertTrue(app.staticTexts["Deleted " + d].waitForExistence(timeout: 5))
      return
    }
  }

  /// Bug 5: a kanban card's long press offers the board's actions and the card file's own.
  func testKanbanCardOffersItsFileActions() throws {
    let board = "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Board\n"
      + "    groupBy: {property: status, direction: ASC}\n    order: [file.name, status]\n"
    let folder = try vault([
      "Overview.base": board, "Atlas.md": "---\nstatus: backlog\n---\n",
      "Birch.md": "---\nstatus: reading\n---\n",
    ])
    launch(folder, "Overview.base")
    let card = app.buttons["kanban.card.Atlas.md"]
    XCTAssertTrue(card.waitForExistence(timeout: 12))
    card.press(forDuration: 0.8)
    XCTAssertTrue(app.buttons["kanban.move.reading"].waitForExistence(timeout: 3))
    for key in [
      "file.rename", "file.move", "file.duplicate", "file.share", "file.copy_path", "file.delete",
    ] {
      XCTAssertTrue(app.buttons[key].exists, key)
    }
    app.buttons["file.rename"].tap()
    let name = app.textFields["sheet.name.field"]
    XCTAssertTrue(name.waitForExistence(timeout: 5))
    XCTAssertEqual(name.value as? String, "Atlas.md")
  }

  /// Second review, bug 1 (blocker): leaving after a failed save keeps the unsaved text and says
  /// why; the core asks the shell to save before it leaves. On a phone the drawer stays shut while
  /// editing (the core's gesture gate), so the way out is ✓: the note stays in editing. With a
  /// docked sidebar (iPad), switching vault keeps the vault too.
  func testAFailedSaveKeepsTheVaultAndTheText() throws {
    let folder = try vault(["Locked.md": "Locked"])
    let file = folder.appendingPathComponent("Locked.md")
    // Restored before the folder is removed (teardown blocks run last first).
    addTeardownBlock {
      try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path)
      try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: file.path)
    }
    launch(folder, "Locked.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    // The vault opened writable; its file and folder now refuse writes.
    try FileManager.default.setAttributes([.posixPermissions: 0o444], ofItemAtPath: file.path)
    try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: folder.path)
    app.buttons["note.edit"].tap()
    let editor = app.textViews["noteEditor"]
    XCTAssertTrue(editor.waitForExistence(timeout: 5))
    editor.typeText("Typed ")
    let typed = try XCTUnwrap(editor.value as? String)
    XCTAssertTrue(typed.contains("Typed "))
    // The autosave fails.
    sleep(2)
    app.buttons["editor.done"].tap()
    let stays = "Your changes couldn't be saved, so the note stays in editing"
    XCTAssertTrue(app.staticTexts[stays].waitForExistence(timeout: 5))
    XCTAssertEqual(title.label, "Locked")
    XCTAssertEqual(app.textViews["noteEditor"].value as? String, typed)
    guard app.buttons["settings.open"].isHittable else { return }
    app.buttons["vault.switch"].tap()
    let documentation = app.buttons["vault.documentation"]
    XCTAssertTrue(app.buttons["sheet.vaults.recent"].firstMatch.waitForExistence(timeout: 4))
    for _ in 0..<4 where !documentation.isHittable { app.collectionViews.firstMatch.swipeUp() }
    documentation.tap()
    let kept = "Your changes couldn't be saved, so \(folder.lastPathComponent) stays open"
    XCTAssertTrue(app.staticTexts[kept].waitForExistence(timeout: 5))
    XCTAssertEqual(title.label, "Locked")
    XCTAssertEqual(app.textViews["noteEditor"].value as? String, typed)
  }

  /// Second review, bug 2: tapping the selected row shows its file again. A plain file named
  /// at launch is not opened (§11, decision 14): it gives its actions and the file the core
  /// remembers stays shown, its row selected; tapping that row shows it again.
  func testTheSelectedRowShowsItsFileAgain() throws {
    let folder = try vault(["A.md": "Alpha", "notes.txt": "plain words"])
    launch(folder, "A.md")
    XCTAssertTrue(title.wait(for: \.label, toEqual: "A", timeout: 10))
    app.terminate()
    launch(folder, "notes.txt")
    XCTAssertTrue(app.descendants(matching: .any)["sheet.file_actions"].waitForExistence(timeout: 10))
    app.swipeDown(velocity: .fast)
    XCTAssertTrue(title.wait(for: \.label, toEqual: "A", timeout: 5))
    reveal()
    let row = app.buttons["A.md"]
    XCTAssertTrue(row.waitForExistence(timeout: 4))
    XCTAssertTrue(row.isSelected, "the core's current file is A.md")
    row.tap()
    XCTAssertTrue(title.wait(for: \.label, toEqual: "A", timeout: 5))
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 5))
  }

  /// Second review, bug 3: Share… in a file row's sheet, above Copy vault-relative path, opens the
  /// system share sheet.
  func testFileActionsShareTheFile() throws {
    let folder = try vault(["A.md": "Alpha", "B.md": "Bee"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    app.buttons["B.md"].press(forDuration: 0.8)
    let actions = app.descendants(matching: .any)["sheet.file_actions"]
    XCTAssertTrue(actions.waitForExistence(timeout: 5))
    let share = actions.buttons["file.share"]
    XCTAssertTrue(share.exists)
    XCTAssertLessThan(share.frame.minY, actions.buttons["file.copy_path"].frame.minY)
    share.tap()
    let sheet = app.descendants(matching: .any).matching(
      NSPredicate(format: "identifier IN %@", ["ActivityListView", "UIActivityContentView"])
    ).firstMatch
    XCTAssertTrue(sheet.waitForExistence(timeout: 8), "no share sheet")
  }

  /// Second review, bug 4: the recent files the builds before the core kept under the vault's old
  /// id come back whole, in order, after the upgrade.
  func testRecentFilesSurviveTheUpgrade() throws {
    let folder = try vault(["A.md": "Alpha", "B.md": "Bee", "C.md": "Sea"])
    struct Saved: Encodable {
      let id: String
      let name: String
      let bookmark: Data
    }
    let saved = [Saved(id: "legacy-id", name: "Old", bookmark: try folder.bookmarkData())]
    let hex = try JSONEncoder().encode(saved).map { String(format: "%02x", $0) }.joined()
    continueAfterFailure = false
    app.launchArguments = [
      "-DatalithVault", folder.path, "-DatalithDocument", "A.md", "-defaultOpenMode", "reading",
      "-recentVaults", "<\(hex)>", "-recentFiles:legacy-id", "(\"C.md\", \"B.md\")",
      "-freshPrefs",
    ]
    app.launch()
    addTeardownBlock { @MainActor in self.app.terminate() }
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    app.typeKey("k", modifierFlags: .command)
    XCTAssertTrue(app.textFields["search.field"].waitForExistence(timeout: 5))
    let rows = ["A.md", "C.md", "B.md"].map { app.buttons["recent." + $0] }
    for row in rows { XCTAssertTrue(row.waitForExistence(timeout: 3), row.identifier) }
    XCTAssertLessThan(rows[0].frame.minY, rows[1].frame.minY)
    XCTAssertLessThan(rows[1].frame.minY, rows[2].frame.minY)
  }

  /// Difference 12: the vault's name opens the switcher, as its chevron does.
  func testVaultNameOpensTheSwitcher() throws {
    let folder = try vault(["A.md": "Alpha"])
    launch(folder, "A.md")
    XCTAssertTrue(app.textViews["note.reading"].waitForExistence(timeout: 10))
    reveal()
    app.staticTexts[folder.lastPathComponent].firstMatch.tap()
    XCTAssertTrue(app.buttons["sheet.vaults.recent"].firstMatch.waitForExistence(timeout: 4))
  }
}
