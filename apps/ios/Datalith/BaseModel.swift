import UIKit
import Observation

extension MobileCatalog {
  @MainActor
  func readableBase(
    source: String, selectedName: String?, showProgress: () -> Void = {}
  ) async -> BaseRequest? {
    let threshold = ContinuousClock.now + .milliseconds(300)
    let request = graphView(source: source, selectedName: selectedName)
    while request.state() == .loading && !Task.isCancelled {
      if ContinuousClock.now >= threshold { showProgress() }
      try? await Task.sleep(for: .milliseconds(20))
    }
    guard !Task.isCancelled, request.state() != .cancelled else {
      request.cancel()
      return nil
    }
    return request
  }
}

final class BasePages {
  let id = UUID()
  let request: BaseRequest
  let info: BaseInfo
  let groups: [BaseGroup]
  private(set) var measuredWidths: [CGFloat] = []
  private let pageSize: UInt32 = 64
  private var pages: [UInt32: [BaseRecord]] = [:]
  private var order: [UInt32] = []

  init(_ request: BaseRequest, info: BaseInfo) {
    self.request = request
    self.info = info
    var items = [BaseGroup]()
    for offset in stride(from: UInt32(0), to: info.groupCount, by: 128) {
      items += request.groups(offset: offset, count: 128)
    }
    groups = items
    if request.views().dropFirst(Int(info.selected)).first?.kind == .table {
      measuredWidths = BaseTable.measure(self)
    }
  }

  func row(_ index: UInt32) -> BaseRecord? {
    guard index < info.count else { return nil }
    let start = index - index % pageSize
    if pages[start] == nil {
      if order.count == 6 { pages[order.removeFirst()] = nil }
      order.append(start)
      pages[start] = request.rows(offset: start, count: pageSize)
    }
    let offset = Int(index - start)
    guard let page = pages[start], page.indices.contains(offset) else { return nil }
    return page[offset]
  }
}

extension BaseIssue {
  var explanation: String {
    guard line > 0 else { return message }
    return positionText(line: UInt64(line), column: column == 0 ? nil : UInt64(column))
      + "\n" + message
  }
}

struct CellBackup: Codable {
  let identity: String
  let path: String
  let label: String
  let text: String
  let note: String?

  enum CodingKeys: String, CodingKey {
    case identity, path, label, note
    case text = "value"
  }

  func saveCopy(in vault: MobileVault) throws -> String {
    guard let note else { throw VaultError.ReadOnly }
    return try vault.saveCopy(path: path, data: note)
  }
}

@Observable final class CellDraft {
  let request: BaseRequest
  let row: UInt32
  let column: UInt32
  let path: String
  let label: String
  let original: String
  let identity: String
  let session: MobileVault
  let initial: String
  let journal: URL
  private(set) var value: String
  var conflict = false
  var discarding = false
  var focused = false

  init(
    request: BaseRequest, record: BaseRecord, column: Int, expected: String, journal: URL,
    identity: String, session: MobileVault
  ) throws {
    guard record.cells.indices.contains(column), record.cells[column].editable,
      let columns = request.info()?.columns, columns.indices.contains(column)
    else { throw VaultError.ReadOnly }
    self.request = request
    row = record.index
    self.column = UInt32(column)
    path = record.path
    label = columns[column].label
    original = expected
    initial = record.cells[column].raw
    value = initial
    self.journal = journal
    self.identity = identity
    self.session = session
  }

  var validation: String? { request.cellError(row: row, column: column, text: value) }
  var changed: Bool { !initial.utf8.elementsEqual(value.utf8) }

  func edit(_ text: String) throws {
    value = text
    guard changed else {
      try clear()
      return
    }
    let snapshot = CellBackup(identity: identity, path: path, label: label, text: text, note: nil)
    try PrivateFiles.write(snapshot, to: journal)
  }

  var backup: CellBackup {
    CellBackup(
      identity: identity, path: path, label: label, text: value, note: try? prepared().source())
  }

  func clear() throws {
    if FileManager.default.fileExists(atPath: journal.path) {
      try FileManager.default.removeItem(at: journal)
    }
  }

  func save(_ submitted: String, in current: MobileVault) throws -> BaseEdit {
    guard session === current else { throw VaultError.Conflict }
    let edit: BaseEdit
    do {
      edit = try prepared(value: submitted)
    } catch VaultError.Conflict {
      throw VaultError.ReadOnly
    }
    try edit.save()
    return edit
  }

  func prepared(value submitted: String? = nil) throws -> BaseEdit {
    let edit = try request.editCell(
      row: row, column: column, expected: original, text: submitted ?? value)
    guard edit.path().utf8.elementsEqual(path.utf8),
      edit.original().utf8.elementsEqual(original.utf8)
    else { throw VaultError.Conflict }
    return edit
  }
}

enum BaseSource {
  static func save(_ source: String, path: String, expected: String, vault: MobileVault) throws {
    if validateBase(source: source) == nil {
      try vault.editBase(path: path, expected: expected, source: source).save()
    } else {
      try vault.save(path: path, expected: expected, data: source)
    }
  }

  static func indent(_ source: String, range: NSRange, outdent: Bool) -> EditorChange? {
    let text = source as NSString
    guard range.location != NSNotFound, NSMaxRange(range) <= text.length else { return nil }
    var cursor = text.lineRange(for: range).location
    var edits = [NSRange]()
    repeat {
      let line = text.lineRange(for: NSRange(location: cursor, length: 0))
      let prefix = text.substring(with: NSRange(location: cursor, length: min(2, line.length)))
      let length =
        prefix.hasPrefix("  ") ? 2 : prefix.hasPrefix(" ") || prefix.hasPrefix("\t") ? 1 : 0
      if !outdent || length > 0 {
        edits.append(NSRange(location: cursor, length: outdent ? length : 0))
      }
      cursor = NSMaxRange(line)
    } while cursor < NSMaxRange(range)
    guard !edits.isEmpty else { return nil }
    let result = NSMutableString(string: source)
    var start = range.location
    var end = NSMaxRange(range)
    for edit in edits.reversed() {
      result.replaceCharacters(in: edit, with: outdent ? "" : "  ")
      let delta = outdent ? -edit.length : 2
      if edit.location <= start { start = max(edit.location, start + delta) }
      end = max(edit.location, end + delta)
    }
    return EditorChange(source: result as String, start: UInt32(start), end: UInt32(end))
  }
}

extension BasePages {
  func createReason(_ column: UInt32) -> String? {
    guard let target = request.boardColumn(column: column) else {
      return text(key: .cannotMoveCard)
    }
    return target.createReason
  }

  func moveRestriction(_ row: BaseRecord, from current: Int) -> String? {
    var reason: String?
    for i in groups.indices where i != current {
      guard let error = request.moveCardError(row: row.index, column: UInt32(i)) else { return nil }
      if reason == nil { reason = error }
    }
    return reason ?? text(key: .cannotMoveCard)
  }

  func move(_ row: BaseRecord, to column: UInt32, in vault: MobileVault) throws -> BaseEdit {
    guard request.moveCardError(row: row.index, column: column) == nil else {
      throw VaultError.ReadOnly
    }
    let source = try vault.readText(path: row.path)
    let edit = try request.moveCard(row: row.index, column: column, expected: source)
    guard edit.path().utf8.elementsEqual(row.path.utf8),
      edit.original().utf8.elementsEqual(source.utf8)
    else { throw VaultError.Conflict }
    try edit.save()
    return edit
  }

  func create(in column: UInt32) throws -> String {
    guard createReason(column) == nil else { throw VaultError.ReadOnly }
    return try request.createCard(column: column)
  }
}

struct BaseTable {
  let order: [Int]
  let pinned: Int?

  init(_ columns: [BaseColumn], table: Bool) {
    var indices = Array(columns.indices)
    if table, let index = columns.firstIndex(where: { $0.source == "file.name" }) {
      pinned = index
      indices.remove(at: index)
      indices.insert(index, at: 0)
    } else {
      pinned = nil
    }
    order = indices
  }

  // Measure once, while loading pages off the main thread. The viewport can change
  // without reading the records again.
  static func measure(_ pages: BasePages) -> [CGFloat] {
    let traits = UITraitCollection(preferredContentSizeCategory: .large)
    let body = UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits)
    let title = UIFont.boldSystemFont(ofSize: body.pointSize)
    let caption = UIFont.preferredFont(forTextStyle: .caption1, compatibleWith: traits)
    func width(_ text: String, _ font: UIFont) -> CGFloat {
      text.split(whereSeparator: \.isNewline).map {
        (String($0) as NSString).size(withAttributes: [.font: font]).width
      }.max() ?? 0
    }

    let columns = pages.info.columns
    var widths = columns.map { width($0.label, caption) }
    for index in 0..<pages.info.count {
      guard !Task.isCancelled, let row = pages.row(index) else { break }
      for i in columns.indices where widths[i] < Tokens.measure * 2 / 3 {
        let cell = row.cells[i]
        let font = columns[i].source == "file.name" ? title : body
        if cell.links.isEmpty {
          widths[i] = max(widths[i], width(cell.text, font))
        } else {
          let edit = cell.editable ? Tokens.rowIos : 0
          for link in cell.links { widths[i] = max(widths[i], width(link.label, font) + edit) }
        }
      }
    }
    return widths
  }

  func widths(_ measured: [CGFloat], viewport: CGFloat, unit: CGFloat) -> [CGFloat] {
    let padding = Tokens.space2 * 2
    let scale = unit / Tokens.rowIos
    var result = measured.map {
      min(Tokens.measure * 2 / 3, max(unit * 2, ceil($0 * scale) + padding))
    }
    if let pinned {
      result[pinned] = min(result[pinned], Self.nameWidth(viewport: viewport, unit: unit))
    }
    let room = viewport - (pinned.map { result[$0] } ?? 0)
    for i in result.indices where i != pinned { result[i] = min(room, result[i]) }
    return result
  }

  static func nameWidth(viewport: CGFloat, unit: CGFloat) -> CGFloat {
    min(viewport * 0.4, unit * 4)
  }
}
