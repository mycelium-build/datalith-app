import XCTest

@testable import Datalith

final class BaseTests: XCTestCase {
  func testDocumentationTableAndUnknownView() async throws {
    let source = try XCTUnwrap(documentationFile(name: "Overview.base"))
    let catalog = try documentationCatalog()
    let graph = catalog.baseView(source: source, selectedName: nil)
    try await waitForResult(graph)
    XCTAssertEqual(graph.state(), .unknownView)
    XCTAssertNotNil(graph.issue())
    XCTAssertEqual(graph.views().last?.name, "Notes")
    let table = catalog.baseView(source: source, selectedName: "Notes")
    try await waitForResult(table)
    let info = try XCTUnwrap(table.info())
    XCTAssertGreaterThan(info.count, 0)
    let pages = BasePages(table, info: info)
    XCTAssertNil(pages.row(info.count))
    let first = try XCTUnwrap(pages.row(0))
    XCTAssertFalse(first.cells.contains(where: \.editable))
    XCTAssertEqual(first.cells.first?.links.first?.destination, .local(path: first.path))
    XCTAssertEqual(pages.row(info.count - 1)?.index, info.count - 1)
  }

  @MainActor func testGraphFirstAndGraphOnlyOpenTheirGraph() async throws {
    let source = try XCTUnwrap(documentationFile(name: "Overview.base"))
    let catalog = try documentationCatalog()
    let result = await catalog.readableBase(source: source, selectedName: nil)
    let request = try XCTUnwrap(result)
    let info = try XCTUnwrap(request.info())
    XCTAssertEqual(request.views()[Int(info.selected)].name, "Wiki")
    XCTAssertEqual(request.views()[Int(info.selected)].kind, .graph)
    let model = try XCTUnwrap(request.graph()).model()
    XCTAssertFalse(model.nodes.isEmpty)
    XCTAssertFalse(model.edges.isEmpty)
    XCTAssertEqual(model.legend.map(\.name), ["Welcome", "Guides", "References", "Formats"])
    let notes = await catalog.readableBase(source: source, selectedName: "Notes")
    XCTAssertEqual(notes?.info()?.selected, 1)
    XCTAssertNil(notes?.graph())
    let graph = await catalog.readableBase(
      source: "views: [{type: graph, name: Map}]", selectedName: nil)
    XCTAssertEqual(graph?.views().map(\.kind), [.graph])
    XCTAssertEqual(graph?.info()?.selected, 0)
    XCTAssertNotNil(graph?.graph())
  }

  private func waitForResult(_ request: BaseRequest) async throws {
    let limit = ContinuousClock.now + .seconds(30)
    while request.state() == .loading && ContinuousClock.now < limit {
      try await Task.sleep(for: .milliseconds(20))
    }
    XCTAssertNotEqual(request.state(), .loading)
  }
}

extension BaseTests {
  func testCellConflictPreservesTypedValueAndExternalText() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let source = "---\nrating: 4\n---\nOriginal"
    let note = root.appending(component: "Example.md")
    try Data(source.utf8).write(to: note)
    let session = MobileVault(provider: Folder(root: root), readOnly: false)
    let index = try session.openCatalog(identity: root.path)
    let request = index.baseView(
      source: "views: [{type: table, name: Notes, order: [file.name, rating]}]", selectedName: nil)
    try await waitForResult(request)
    let record = try XCTUnwrap(request.rows(offset: 0, count: 1).first)
    let journal = root.appending(component: ".cell")
    let draft = try CellDraft(
      request: request, record: record, column: 1, expected: source, journal: journal,
      identity: root.path, session: session)
    try draft.edit("4x")
    XCTAssertNotNil(draft.validation)
    let copy = try JSONDecoder().decode(CellBackup.self, from: Data(contentsOf: journal))
    XCTAssertEqual(copy.text, "4x")
    XCTAssertEqual(copy.identity, root.path)
    let checkpoint = try JSONDecoder().decode(Recent.Draft.self, from: Data(contentsOf: journal))
    XCTAssertEqual(checkpoint.path, record.path)
    XCTAssertEqual(checkpoint.value, "4x")
    try draft.edit("5")
    XCTAssertNil(draft.validation)
    let reconnected = MobileVault(provider: Folder(root: root), readOnly: false)
    XCTAssertThrowsError(try draft.save("5", in: reconnected)) {
      XCTAssertEqual($0 as? VaultError, .Conflict)
    }
    XCTAssertEqual(try session.readText(path: record.path), source)
    let edit = try draft.prepared()
    try edit.save()
    XCTAssertEqual(try session.readText(path: record.path), edit.source())
    try edit.undo()
    XCTAssertEqual(try Data(contentsOf: note), Data(source.utf8))
    let external = source + " outside"
    try session.save(path: record.path, expected: source, data: external)
    XCTAssertThrowsError(try edit.save()) { XCTAssertEqual($0 as? VaultError, .Conflict) }
    let path = try draft.backup.saveCopy(in: session)
    XCTAssertNotEqual(path, record.path)
    XCTAssertEqual(try session.readText(path: path), edit.source())
    XCTAssertEqual(try session.readText(path: record.path), external)
  }
}

extension BaseTests {
  @MainActor
  func testDefinitionAutosavesInvalidSourceAndReopensWithoutNormalization() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let vault = MobileVault(provider: Folder(root: root), readOnly: false)
    let path = try vault.createItem(parent: "", kind: .newBase, name: "Books")
    let original = try vault.readText(path: path)
    let writer = try Autosave(
      session: vault, identity: root.path, path: path, source: original, directory: root)
    let draft = "views: [\r\n# 🌙\r\n"
    writer.edit(draft)
    let saved = await writer.flush()
    XCTAssertTrue(saved)
    let opened = try vault.readText(path: path)
    XCTAssertEqual(Data(opened.utf8), Data(draft.utf8))
    XCTAssertNotNil(validateBase(source: opened))
    let repaired = "views: [{type: list, name: Books}]\r\n# 🌙\r\n"
    writer.edit(repaired)
    let finished = await writer.flush()
    XCTAssertTrue(finished)
    XCTAssertEqual(Data(try vault.readText(path: path).utf8), Data(repaired.utf8))
    try vault.editBase(path: path, expected: draft, source: repaired).undo()
    XCTAssertEqual(Data(try vault.readText(path: path).utf8), Data(draft.utf8))
  }

  func testDefinitionIndentPreservesSelectionOnMultipleLines() throws {
    let lines = "é🌙\r\n  name: Table\r\nother: text"
    let range = (lines as NSString).range(of: "é🌙\r\n  name: Table")
    let added = try XCTUnwrap(BaseSource.indent(lines, range: range, outdent: false))
    XCTAssertEqual(added.source, "  é🌙\r\n    name: Table\r\nother: text")
    let selection = NSRange(location: Int(added.start), length: Int(added.end - added.start))
    let restored = try XCTUnwrap(BaseSource.indent(added.source, range: selection, outdent: true))
    XCTAssertEqual(restored.source, lines)
    XCTAssertEqual(Int(restored.start), range.location)
    XCTAssertEqual(Int(restored.end), NSMaxRange(range))
  }
}

extension BaseTests {
  func testCardCoverMoveUndoAndCreation() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    let folder = root.appending(component: "Books")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let source = "---\r\nstatus: Todo # keep\r\ncover: 'Art.png'\r\n---\r\n🌙"
    try Data(source.utf8).write(to: folder.appending(component: "A.md"))
    try Data("art".utf8).write(to: folder.appending(component: "Art.png"))
    try Data("---\nstatus: Done\n---\n".utf8).write(to: root.appending(component: "B.md"))
    let session = MobileVault(provider: Folder(root: root), readOnly: false)
    let index = try session.openCatalog(identity: root.path)
    let yaml = """
      filters: 'file.ext == "md"'
      views:
        - {type: kanban, name: Board, groupBy: {property: status}, image: cover}
        - {type: kanban, name: Folders, groupBy: {property: file.folder}}
        - {type: cards, name: Books, image: cover, imageFit: contain, cardSize: 211}
      """
    let board = index.baseView(source: yaml, selectedName: nil)
    try await waitForResult(board)
    let pages = BasePages(board, info: try XCTUnwrap(board.info()))
    let row = try XCTUnwrap(pages.row(1))
    XCTAssertEqual(row.image, .local(path: "Books/Art.png"))
    XCTAssertEqual(pages.groups.first?.label, "Done")
    let edit = try pages.move(row, to: 0, in: session)
    XCTAssertEqual(
      try session.readText(path: row.path),
      source.replacingOccurrences(of: "Todo", with: "\"Done\""))
    try edit.undo()
    XCTAssertEqual(Data(try session.readText(path: row.path).utf8), Data(source.utf8))
    let created = try pages.create(in: 0)
    XCTAssertTrue(try session.readText(path: created).contains("Done"))
    let folders = index.baseView(source: yaml, selectedName: "Folders")
    try await waitForResult(folders)
    let grouped = BasePages(folders, info: try XCTUnwrap(folders.info()))
    let books = try XCTUnwrap(
      grouped.groups.indices.first { folders.boardColumn(column: UInt32($0))?.folder == "Books" })
    let first = try XCTUnwrap(grouped.row(grouped.groups[books].offset))
    XCTAssertNotNil(folders.moveCardError(row: first.index, column: UInt32(books)))
    XCTAssertThrowsError(try grouped.move(first, to: UInt32(books), in: session))
    let movable = try XCTUnwrap(
      (0..<grouped.info.count).compactMap { grouped.row($0) }.first { $0.path == "B.md" })
    XCTAssertNil(folders.moveCardError(row: movable.index, column: UInt32(books)))
    let relocation = try grouped.move(movable, to: UInt32(books), in: session)
    XCTAssertEqual(relocation.path(), "Books/B.md")
    XCTAssertEqual(relocation.relocation()?.path, "Books/B.md")
    XCTAssertEqual(try session.readText(path: relocation.path()), "---\nstatus: Done\n---\n")
    XCTAssertFalse(FileManager.default.fileExists(atPath: root.appending(component: "B.md").path))
    try relocation.undo()
    XCTAssertEqual(relocation.path(), "B.md")
    XCTAssertEqual(try session.readText(path: "B.md"), "---\nstatus: Done\n---\n")
    XCTAssertEqual(try grouped.create(in: UInt32(books)), "Books/New Note.md")
    let cards = index.baseView(source: yaml, selectedName: "Books")
    try await waitForResult(cards)
    XCTAssertEqual(cards.cardLayout()?.width, 211)
    XCTAssertEqual(cards.cardLayout()?.contain, true)
  }
}

extension BaseTests {
  func testCellJournalIsExportableOnlyFromItsVault() throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let owner = try Recent.identify(root, among: [])
    let other = try Recent.identify(root.deletingLastPathComponent(), among: [])
    let checkpoint = CellBackup(
      identity: owner.id, path: "A.md", label: "Price", text: "🌙", note: nil)
    try JSONEncoder().encode(checkpoint).write(to: root.appending(component: "pending.cell"))
    XCTAssertTrue(try Recent.hasDraft(identity: owner.id, known: [owner, other], directory: root))
    XCTAssertEqual(try owner.drafts(directory: root).first?.value, "🌙")
    XCTAssertTrue(try other.drafts(directory: root).isEmpty)
    XCTAssertFalse(try Recent.hasDraft(identity: other.id, known: [owner, other], directory: root))
  }
}

extension BaseTests {
  @MainActor func testFolderBoardUpdatesHistoryBacklinksAndUndo() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    let manager = FileManager.default
    for name in ["Old", "Books"] {
      try manager.createDirectory(at: root.appending(component: name), withIntermediateDirectories: true)
    }
    defer { try? manager.removeItem(at: root) }
    let source = "views: [{type: kanban, name: Folder, groupBy: {property: file.folder}}]"
    let files = ["Old/A.md": "[[Old/A]]", "Books/Z.md": "Body", "Links.md": "[[Old/A]]", "Board.base": source]
    for (name, value) in files { try Data(value.utf8).write(to: root.appending(path: name)) }
    let folder = Folder(root: root)
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: root.path, folder: folder)
    vault.name = "Folder"
    vault.foreground()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    let catalog = try XCTUnwrap(vault.catalog)
    vault.current = try XCTUnwrap(vault.entries.first { $0.path == "Board.base" })
    vault.source = source
    vault.history = [try XCTUnwrap(vault.entries.first { $0.path == "Old/A.md" })]
    vault.forward = vault.history
    vault.lastDrawerFile = "Old/A.md"
    let request = catalog.baseView(source: source, selectedName: nil)
    try await waitForResult(request)
    let pages = BasePages(request, info: try XCTUnwrap(request.info()))
    let row = try XCTUnwrap(request.rows(offset: 0, count: 10).first { $0.path == "Old/A.md" })
    let books = try XCTUnwrap(
      pages.groups.indices.first { request.boardColumn(column: UInt32($0))?.folder == "Books" })
    vault.changeBoard(pages, column: UInt32(books), moving: row)
    while vault.busy { await Task.yield() }
    XCTAssertNil(vault.error)
    let edit = try XCTUnwrap(vault.baseUndo)
    XCTAssertEqual(vault.history.first?.path, "Books/A.md")
    XCTAssertEqual(vault.forward.first?.path, "Books/A.md")
    XCTAssertEqual(vault.lastDrawerFile, "Books/A.md")
    XCTAssertTrue(vault.entries.contains { $0.path == "Books/A.md" })
    XCTAssertEqual(try core.readText(path: "Links.md"), "[[Books/A]]")
    XCTAssertEqual(try core.readText(path: "Books/A.md"), "[[Books/A]]")
    vault.undoBase(edit)
    while vault.busy { await Task.yield() }
    XCTAssertNil(vault.error)
    XCTAssertNil(vault.baseUndo)
    XCTAssertEqual(vault.history.first?.path, "Old/A.md")
    XCTAssertEqual(vault.forward.first?.path, "Old/A.md")
    XCTAssertEqual(vault.lastDrawerFile, "Old/A.md")
    XCTAssertEqual(try core.readText(path: "Links.md"), "[[Old/A]]")
    XCTAssertEqual(try core.readText(path: "Old/A.md"), "[[Old/A]]")
  }
}

extension BaseTests {
  func testPinnedNamePreservesSourceIndicesAndLimitsPhoneWidth() {
    let columns = [
      BaseColumn(source: "rating", label: "Rating"),
      BaseColumn(source: "file.name", label: "Title"),
      BaseColumn(source: "file.folder", label: "Folder"),
    ]
    let table = BaseTable(columns, table: true)
    XCTAssertEqual(table.pinned, 1)
    XCTAssertEqual(table.order, [1, 0, 2])
    XCTAssertEqual(BaseTable(columns, table: false).order, [0, 1, 2])
    XCTAssertNil(BaseTable([columns[0]], table: true).pinned)
    XCTAssertEqual(BaseTable.nameWidth(viewport: 320, unit: 88), 128)
    XCTAssertEqual(BaseTable.nameWidth(viewport: 960, unit: 44), 176)
    let widths = table.widths([5, 600, 205], viewport: 400, unit: 44)
    XCTAssertEqual(widths, [88, 160, 221])
    XCTAssertEqual(table.widths([900, 45, 205], viewport: 400, unit: 44), [312, 88, 221])
    XCTAssertEqual(table.widths([900, 45, 205], viewport: 960, unit: 44), [480, 88, 221])
  }
}

extension BaseTests {
  @MainActor func testUnsafeCellKeepsDraftAndOriginalWithoutConflict() async throws {
    for value in ["|\n  Before\n  more", "&anchor Before"] {
      let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
      defer { try? FileManager.default.removeItem(at: root) }
      let original = "---\nstatus: \(value)\n---\nOriginal"
      let note = root.appending(component: "Book.md")
      try Data(original.utf8).write(to: note)
      let folder = Folder(root: root)
      let core = MobileVault(provider: folder, readOnly: false)
      let vault = Vault(core: core, identity: root.path, folder: folder)
      let catalog = try core.openCatalog(identity: root.path)
      let request = catalog.baseView(
        source: "views: [{type: table, name: Books, order: [file.name, status]}]", selectedName: nil)
      try await waitForResult(request)
      let record = try XCTUnwrap(request.rows(offset: 0, count: 1).first)
      let journal = root.appending(component: ".cell")
      let draft = try CellDraft(
        request: request, record: record, column: 1, expected: original, journal: journal,
        identity: root.path, session: core)
      vault.cell = draft
      try draft.edit("After")
      vault.saveCell()
      while vault.busy { await Task.yield() }
      XCTAssertEqual(vault.error, text(key: .readOnlyCell))
      XCTAssertFalse(draft.conflict)
      XCTAssertEqual(vault.cell?.value, "After")
      let saved = try JSONDecoder().decode(CellBackup.self, from: Data(contentsOf: journal))
      XCTAssertEqual(saved.text, "After")
      XCTAssertThrowsError(try saved.saveCopy(in: core))
      XCTAssertEqual(try core.entries().map(\.path), ["Book.md"])
      XCTAssertEqual(try Data(contentsOf: note), Data(original.utf8))
    }
  }
}

extension BaseTests {
  @MainActor func testOccupiedBoardDestinationOutsideFilterPreservesBothNotes() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    for name in ["Old", "Books"] {
      try FileManager.default.createDirectory(
        at: root.appending(component: name), withIntermediateDirectories: true)
    }
    defer { try? FileManager.default.removeItem(at: root) }
    let source = """
      filters: 'visible == true'
      views: [{type: kanban, name: Folder, groupBy: {property: file.folder}}]
      """
    let note = "---\nvisible: true\n---\nSource"
    let files = ["Old/A.md": note, "Books/Z.md": note, "Books/A.md": "Destination", "Board.base": source]
    for (name, value) in files { try Data(value.utf8).write(to: root.appending(path: name)) }
    let folder = Folder(root: root)
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: root.path, folder: folder)
    vault.name = "Folder"
    vault.foreground()
    let deadline = ContinuousClock.now + .seconds(10)
    while vault.indexState == .loading && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    let catalog = try XCTUnwrap(vault.catalog)
    vault.current = try XCTUnwrap(vault.entries.first { $0.path == "Board.base" })
    vault.source = source
    let request = catalog.baseView(source: source, selectedName: nil)
    try await waitForResult(request)
    let pages = BasePages(request, info: try XCTUnwrap(request.info()))
    let row = try XCTUnwrap(request.rows(offset: 0, count: 10).first { $0.path == "Old/A.md" })
    let books = try XCTUnwrap(
      pages.groups.indices.first { request.boardColumn(column: UInt32($0))?.folder == "Books" })
    vault.changeBoard(pages, column: UInt32(books), moving: row)
    while vault.busy { await Task.yield() }
    XCTAssertEqual(vault.error, text(key: .occupiedPath) + "Books/A.md")
    XCTAssertNil(vault.baseUndo)
    XCTAssertEqual(try core.readText(path: "Old/A.md"), note)
    XCTAssertEqual(try core.readText(path: "Books/A.md"), "Destination")
  }
}

extension BaseTests {
  @MainActor func testUnchangedCellPreservesPreviousUndo() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    let source = "---\nstatus: lu\n---\nOriginal"
    try Data(source.utf8).write(to: root.appending(component: "Book.md"))
    let folder = Folder(root: root)
    let core = MobileVault(provider: folder, readOnly: false)
    let vault = Vault(core: core, identity: root.path, folder: folder)
    let catalog = try core.openCatalog(identity: root.path)
    let request = catalog.baseView(
      source: "views: [{type: table, name: Books, order: [file.name, status]}]", selectedName: nil)
    try await waitForResult(request)
    let record = try XCTUnwrap(request.rows(offset: 0, count: 1).first)
    let journal = root.appending(component: ".cell")
    let prior = try request.editCell(row: record.index, column: 1, expected: source, text: "done")
    for previous in [nil, prior] {
      vault.baseUndo = previous
      let draft = try CellDraft(
        request: request, record: record, column: 1, expected: source, journal: journal,
        identity: root.path, session: core)
      vault.cell = draft
      try draft.edit("lu ")
      vault.saveCell()
      while vault.busy { await Task.yield() }
      XCTAssertNil(vault.cell)
      XCTAssertNil(vault.error)
      XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
      XCTAssertTrue(vault.baseUndo === previous)
      XCTAssertEqual(try core.readText(path: "Book.md"), source)
    }
  }
}

extension BaseTests {
  func testBoardLiftRequiresAWritableDestination() async throws {
    let root = URL.temporaryDirectory.appending(component: UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }
    for name in ["Alpha", "Beta"] {
      try Data("---\nstatus: \(name)\n---\n".utf8).write(to: root.appending(component: name + ".md"))
    }
    for readOnly in [true, false] {
      let core = MobileVault(provider: Folder(root: root), readOnly: readOnly)
      let catalog = try core.openCatalog(identity: root.path)
      for property in ["status", "formula.group", "file.name"] {
        let source = """
          formulas: {group: 'file.name'}
          views: [{type: kanban, name: Board, groupBy: {property: \(property)}}]
          """
        let request = catalog.baseView(source: source, selectedName: nil)
        try await waitForResult(request)
        let pages = BasePages(request, info: try XCTUnwrap(request.info()))
        XCTAssertEqual(pages.groups.count, 2)
        let row = try XCTUnwrap(pages.row(0))
        if readOnly || property != "status" {
          let reason = try XCTUnwrap(pages.moveRestriction(row, from: 0))
          XCTAssertEqual(reason, request.moveCardError(row: 0, column: 1))
          XCTAssertThrowsError(try pages.move(row, to: 1, in: core))
        } else {
          XCTAssertNil(pages.moveRestriction(row, from: 0))
        }
      }
    }
  }
}
