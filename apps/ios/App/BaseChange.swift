import Foundation

enum BaseChange {
  case definition(Entry, String, String)
  case cell(BaseRequest, BaseSelection, String, String)
  case move(BaseRequest, BaseRecord, UInt32)
  case create(BaseRequest, UInt32)

  func apply(_ folder: OpenFolder, opened: Set<String>) throws -> FileChange.Result {
    var result = FileChange.Result(folder: folder)
    switch self {
    case let .definition(entry, original, source):
      try folder.vault.editBase(path: entry.path, expected: original, source: source).save()
    case let .cell(request, key, expected, value):
      let edit = try request.editCell(row: key.row.index, column: UInt32(key.column), expected: expected, text: value)
      try edit.save()
    case let .move(request, row, column):
      let expected = try folder.vault.readText(path: row.path)
      let edit = try request.moveCard(row: row.index, column: column, expected: expected)
      try edit.save()
      if let relocation = edit.relocation(), let entry = folder.files[row.path] {
        result.relocate(entry, to: relocation)
      }
    case let .create(request, column):
      result.open = try request.createCard(column: column)
    }
    try folder.catalog.refresh()
    try result.reload(opened)
    return result
  }
}
