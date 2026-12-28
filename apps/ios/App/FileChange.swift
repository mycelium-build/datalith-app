import Foundation

enum FileChange {
  case create(String, TextKey, String)
  case rename(Entry, String)
  case move(Entry, String)
  case duplicate(Entry)
  case delete(Entry)
  case undo(UndoOption)
  case toggle(Entry, String, UInt32)

  struct Result {
    var folder: OpenFolder
    var moved: (old: String, new: String)?
    var removed: String?
    var open: String?
    var edit = false
    var expand: String?
    var undo: UndoOption?
    var warning: String?
    var linksUpdated = 0
    var documents: [String: OpenDocument] = [:]

    func destination(_ path: String) -> String? {
      if let removed, path == removed || path.hasPrefix(removed + "/") { return nil }
      if let moved, path == moved.old || path.hasPrefix(moved.old + "/") {
        return moved.new + path.dropFirst(moved.old.count)
      }
      return path
    }

    mutating func reload(_ opened: Set<String>) throws {
      try folder.refresh()
      var paths = Set(opened.compactMap(destination))
      if let new = open { paths.insert(new) }
      for path in paths {
        if let entry = folder.files[path] {
          documents[path] = try? OpenDocument(entry: entry, folder: folder)
        }
      }
    }

    mutating func relocate(_ entry: Entry, to result: Relocation) {
      moved = (entry.path, result.path)
      linksUpdated = result.updated.count
      expand = (result.path as NSString).deletingLastPathComponent
      if !result.failed.isEmpty {
        warning = "Some links couldn’t be updated in " + result.failed.joined(separator: ", ")
      }
    }
  }

  func execute(in folder: OpenFolder, opened: Set<String>) throws -> Result {
    var result = Result(folder: folder)
    let catalog = folder.catalog
    switch self {
    case let .create(parent, kind, name):
      let path = try folder.vault.createItem(parent: parent, kind: kind, name: name)
      result.expand = kind == .newFolder ? path : parent
      if kind != .newFolder { result.open = path }
      result.edit = kind == .newNote
    case let .rename(entry, name):
      result.relocate(entry, to: try catalog.renameItem(path: entry.path, name: name))
    case let .move(entry, parent):
      result.relocate(entry, to: try catalog.moveItem(path: entry.path, parent: parent))
    case let .duplicate(entry):
      let path = try catalog.duplicate(path: entry.path)
      if entry.folder { result.expand = path } else { result.open = path }
    case let .delete(entry):
      try catalog.deleteItem(path: entry.path)
      result.removed = entry.path
      result.undo = try catalog.undoOptions().first { $0.path == entry.path }
    case let .toggle(entry, source, offset):
      guard !folder.readOnly, let text = toggleCheckbox(source: source, offset: offset) else {
        throw VaultError.Unavailable
      }
      try folder.vault.save(path: entry.path, expected: source, data: text)
      try catalog.refresh()
    case let .undo(option):
      let path = try catalog.undoDeleteById(id: option.id)
      result.expand = (path as NSString).deletingLastPathComponent
    }
    try result.reload(opened)
    return result
  }
}

extension NoteTabs {
  var opened: Set<String> { Set(tabs.compactMap { $0.document?.entry.path }) }
}

extension VaultError {
  var message: String {
    switch self {
    case .Conflict: "A file with that name already exists or was changed elsewhere."
    case .ReadOnly: "This folder is read-only."
    case .Unavailable: "The file is unavailable. Check the folder and try again."
    case .UnlistedChildren: "This folder contains hidden or unsupported files."
    case .Indexing: "The folder is still being indexed. Try again in a moment."
    case .CannotRestore: "The file couldn’t be backed up. Nothing was deleted."
    case .CacheBusy: "The folder is busy. Try again in a moment."
    }
  }
}
