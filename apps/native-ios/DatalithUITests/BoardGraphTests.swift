import XCTest

@MainActor
final class BoardGraphTests: XCTestCase {
  // Zero forces keep the node positions deterministic during physical gesture assertions.
  private let stationaryGraph = """
    - type: graph
      name: Wiki
      display:
        node: {size: 3}
        orphan: {show: true, node: {size: 3}}
      physics:
        center: {strength: 0}
        repulsion: {strength: 0}
        link: {strength: 0}
    """

  private func launch(
    graph: String? = nil, secondCard: Bool = false, textSize: UIContentSizeCategory? = nil
  ) throws -> (XCUIApplication, URL) {
    continueAfterFailure = false
    let vault = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: false)
    addTeardownBlock { try FileManager.default.removeItem(at: vault) }
    let board = """
      - type: kanban
        name: Board
        groupBy: {property: status, direction: ASC}
        order: [file.name, status]
      """
    let yaml = "filters: 'file.ext == \"md\"'\nviews:\n" + (graph ?? board)
    try yaml.write(
      to: vault.appendingPathComponent("Overview.base"), atomically: true, encoding: .utf8)
    var notes = [("Atlas", "backlog", "[[Birch]]"), ("Birch", "reading", "")]
    if secondCard { notes.append(("Beryl", "backlog", "")) }
    for (name, status, link) in notes {
      try "---\nstatus: \(status)\n---\n\(link)\n".write(
        to: vault.appendingPathComponent(name + ".md"),
        atomically: true, encoding: .utf8)
    }
    let app = XCUIApplication()
    app.launchArguments = ["-DatalithVault", vault.path, "-DatalithDocument", "Overview.base"]
    if let textSize { app.launchArguments += ["-UIPreferredContentSizeCategoryName", textSize.rawValue] }
    app.launch()
    addTeardownBlock { @MainActor in app.terminate() }
    let action = graph != nil ? "graph.find" : "kanban.new"
    XCTAssertTrue(app.buttons[action].waitForExistence(timeout: 12))
    return (app, vault)
  }

  func testVoiceOverActivatesFocusedCardFromAnotherCard() throws {
    try checkVoiceOverActivation(fromBlankSpace: false)
  }

  func testVoiceOverActivatesFocusedCardFromBlankSpace() throws {
    try checkVoiceOverActivation(fromBlankSpace: true)
  }

  private func checkVoiceOverActivation(fromBlankSpace: Bool) throws {
    guard #available(iOS 27, *) else { throw XCTSkip("VoiceOver service requires iOS 27") }
    let orientation = XCUIDevice.shared.orientation
    let testLandscape = fromBlankSpace && UIDevice.current.userInterfaceIdiom == .pad
    XCUIDevice.shared.orientation = testLandscape ? .landscapeLeft : .portrait
    addTeardownBlock { @MainActor in XCUIDevice.shared.orientation = orientation }
    let (app, _) = try launch(secondCard: true)
    let target = app.buttons["kanban.card.Beryl.md"]
    let other = app.buttons["kanban.card.Atlas.md"]
    XCTAssertTrue(target.isHittable && other.isHittable)
    let voiceOver = XCUIDevice.shared.voiceOverService
    let wasEnabled = voiceOver.isEnabled
    try voiceOver.enable()
    addTeardownBlock { @MainActor in
      if !wasEnabled { try voiceOver.disable() }
    }

    var speech = (try? voiceOver.currentSpeech().utterance) ?? ""
    for _ in 0..<40 where !speech.contains("Beryl, status") {
      speech = try voiceOver.moveForward().utterance
    }
    XCTAssertTrue(speech.contains("Beryl, status"), speech)
    let snapshot = XCTAttachment(string: speech + "\n" + app.debugDescription)
    snapshot.name = "Focused board card"
    snapshot.lifetime = .keepAlways
    add(snapshot)

    let title = app.staticTexts["documentTitle"]
    if fromBlankSpace {
      let blank = app.coordinate(withNormalizedOffset: CGVector(dx: 0.52, dy: 0.78))
      blank.tap()
      XCTAssertEqual(title.label, "Overview")
      XCTAssertTrue((try voiceOver.currentSpeech().utterance).contains("Beryl"))
      blank.doubleTap()
    } else {
      other.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).doubleTap()
    }
    XCTAssertTrue(title.wait(for: \.label, toEqual: "Beryl", timeout: 5))
  }

  func testMoveViaCardSheetWritesGroupAndRemovesEmptyColumn() throws {
    let (app, vault) = try launch()
    let card = app.buttons["kanban.card.Atlas.md"]
    card.press(forDuration: 0.8)
    let destination = app.buttons["kanban.move.reading"]
    XCTAssertTrue(destination.waitForExistence(timeout: 3))
    destination.tap()
    let reading = app.buttons["kanban.tab.reading"]
    XCTAssertTrue(reading.wait(for: \.label, toEqual: "reading (2)", timeout: 8))
    XCTAssertFalse(app.buttons["kanban.tab.backlog"].exists)
    let note = try String(contentsOf: vault.appendingPathComponent("Atlas.md"), encoding: .utf8)
    XCTAssertTrue(note.contains("status: reading"))
    XCTAssertTrue(card.wait(for: \.isHittable, toEqual: true, timeout: 4))
  }

  func testNewCardReturnCreatesTwiceInCurrentColumn() throws {
    let (app, vault) = try launch()
    app.buttons["kanban.tab.reading"].tap()
    app.buttons["kanban.new"].tap()
    let field = app.textFields["kanban.title"]
    XCTAssertTrue(field.waitForExistence(timeout: 4))
    for title in ["Another book", "Last book"] {
      field.typeText(title + "\n")
      let file = vault.appendingPathComponent(title + ".md")
      let exists = NSPredicate { _, _ in FileManager.default.fileExists(atPath: file.path) }
      let written = XCTNSPredicateExpectation(predicate: exists, object: nil)
      XCTAssertEqual(XCTWaiter.wait(for: [written], timeout: 5), .completed)
      XCTAssertTrue(try String(contentsOf: file, encoding: .utf8).contains("status: reading"))
      XCTAssertTrue(field.exists)
    }
    app.terminate()
    app.launch()
    XCTAssertTrue(
      app.buttons["kanban.tab.reading"].wait(for: \.label, toEqual: "reading (3)", timeout: 6))
  }

  func testDraggingToAColumnTabMovesTheCard() throws {
    let (app, vault) = try launch()
    let card = app.buttons["kanban.card.Atlas.md"]
    let tab = app.buttons["kanban.tab.reading"]
    card.press(forDuration: 0.8, thenDragTo: tab)
    XCTAssertTrue(tab.wait(for: \.label, toEqual: "reading (2)", timeout: 5))
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
    let note = try String(contentsOf: vault.appendingPathComponent("Atlas.md"), encoding: .utf8)
    XCTAssertTrue(note.contains("status: reading"))
  }

  func testDragAcrossTheBoard() throws {
    let (app, _) = try launch()
    let card = app.buttons["kanban.card.Atlas.md"]
    let tab = app.buttons["kanban.tab.reading"]
    let start = card.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    if UIDevice.current.userInterfaceIdiom == .pad {
      if app.buttons["sidebar.toggle"].exists && !app.buttons["kanban.card.Birch.md"].isHittable {
        app.buttons["sidebar.toggle"].tap()
      }
      card.press(forDuration: 0.8, thenDragTo: app.buttons["kanban.card.Birch.md"])
    } else {
      let edge = app.coordinate(withNormalizedOffset: .zero)
        .withOffset(CGVector(dx: app.frame.maxX - 16, dy: card.frame.midY))
      start.press(forDuration: 0.8, thenDragTo: edge, withVelocity: .slow, thenHoldForDuration: 1.2)
    }
    XCTAssertTrue(tab.wait(for: \.label, toEqual: "reading (2)", timeout: 5))
    XCTAssertFalse(app.buttons["kanban.tab.backlog"].exists)
    XCTAssertFalse(app.buttons["closeSidebar"].exists)
  }

  func testLongPressSelectsGraphNodeWithoutOpeningIt() throws {
    let (app, _) = try launch(graph: stationaryGraph)
    let node = app.buttons["graph.node.Atlas.md"]
    XCTAssertTrue(node.waitForExistence(timeout: 5))
    node.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.8)
    XCTAssertTrue(node.isSelected)
    XCTAssertFalse(app.buttons["nav.back"].isEnabled)
  }

  func testGraphTapOpensNoteInHistory() throws {
    let (app, _) = try launch(graph: stationaryGraph)
    let node = app.buttons["graph.node.Atlas.md"]
    XCTAssertTrue(node.waitForExistence(timeout: 5))
    node.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    XCTAssertTrue(app.staticTexts["documentTitle"].wait(for: \.label, toEqual: "Atlas", timeout: 5))
    app.buttons["nav.back"].tap()
    XCTAssertTrue(app.buttons["graph.find"].waitForExistence(timeout: 5))
    XCTAssertTrue(app.buttons["nav.forward"].isEnabled)
  }

  private func findAtlas(_ app: XCUIApplication) -> XCUIElement {
    app.buttons["graph.find"].tap()
    let field = app.textFields["graph.query"]
    XCTAssertTrue(field.waitForExistence(timeout: 4))
    field.typeText("tla")
    let result = app.buttons["graph.result.Atlas.md"]
    XCTAssertTrue(result.exists)
    XCTAssertFalse(app.buttons["graph.result.Birch.md"].exists)
    result.tap()
    let node = app.buttons["graph.node.Atlas.md"]
    XCTAssertTrue(node.wait(for: \.isSelected, toEqual: true, timeout: 4))
    // At 2.5× the selected 12-point radius is at least 75 points across.
    let zoomed = NSPredicate { _, _ in node.frame.width >= 74.9 }
    XCTAssertEqual(
      XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: zoomed, object: nil)], timeout: 4),
      .completed)
    return node
  }

  func testFindSelectsAndCentersMatchingNode() throws {
    let classified = """
      - type: graph
        name: Wiki
        classes:
          - name: Reading queue
            filters: 'status == "reading"'
            node: {color: 'oklch(70% 0.15 250)'}
          - name: Unread books
            filters: 'status == "backlog"'
            node: {color: 'oklch(72% 0.15 55)'}
        display:
          node: {size: 3}
          orphan: {show: true, node: {size: 3}}
      """
    let (app, _) = try launch(graph: classified, textSize: .accessibilityExtraExtraExtraLarge)
    app.buttons["graph.fit"].tap()
    let canvas = app.descendants(matching: .any)["graph.canvas"].firstMatch.frame
    let legend = app.staticTexts["Reading queue"].firstMatch
    XCTAssertLessThanOrEqual(canvas.maxY, legend.frame.minY)
    for name in ["Atlas.md", "Birch.md"] {
      let node = app.buttons["graph.node." + name].frame
      XCTAssertTrue(canvas.contains(CGPoint(x: node.midX, y: node.midY)))
    }
    let node = findAtlas(app)
    let centred = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
      let frame = node.frame
      return abs(frame.midX - canvas.midX) < 2 && abs(frame.midY - canvas.midY) < 2
    }, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [centred], timeout: 5), .completed)
    XCTAssertTrue(node.isHittable)
  }

  func testPinchChangesNodeScaleAndFitRestoresOverview() throws {
    let (app, _) = try launch(graph: stationaryGraph)
    let node = findAtlas(app)
    let before = node.frame.width
    node.pinch(withScale: 2, velocity: 2)
    XCTAssertGreaterThan(node.frame.width, before * 1.15)
    app.buttons["graph.fit"].tap()
    XCTAssertLessThan(node.frame.width, before)
  }

  func testOneFingerNodeDragLeavesCameraAndHistoryAlone() throws {
    let (app, _) = try launch(graph: stationaryGraph)
    let atlas = app.buttons["graph.node.Atlas.md"]
    let birch = app.buttons["graph.node.Birch.md"]
    XCTAssertTrue(atlas.waitForExistence(timeout: 5))
    let origin = atlas.frame
    let other = birch.frame
    let dx: CGFloat = origin.midX < other.midX ? 55 : -55
    let start = atlas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    let end = start.withOffset(CGVector(dx: dx, dy: 26))
    start.press(forDuration: 0.12, thenDragTo: end)
    XCTAssertEqual(atlas.frame.midX - origin.midX, dx, accuracy: 6)
    XCTAssertEqual(atlas.frame.midY - origin.midY, 26, accuracy: 6)
    XCTAssertEqual(birch.frame.midX, other.midX, accuracy: 2)
    XCTAssertEqual(birch.frame.midY, other.midY, accuracy: 2)
    XCTAssertFalse(app.buttons["nav.back"].isEnabled)
  }
}
