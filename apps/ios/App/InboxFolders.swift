import Foundation
import Synchronization

extension FolderProvider: InboxSource {
  func readFoldersToml(path: String) throws -> Data? {
    try coordinatedRead(location(path, hidden: true)) { file in
      do { return try Data(contentsOf: file) }
      catch CocoaError.fileReadNoSuchFile { return nil }
    }
  }

  func isFolder(path: String) throws -> Bool {
    // Hidden paths and symbolic links are never destinations.
    guard let folder = try? location(path) else { return false }
    return try coordinatedRead(folder, options: .immediatelyAvailableMetadataOnly) { folder in
      do { return try folder.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true }
      catch CocoaError.fileReadNoSuchFile { return false }
    }
  }

  func quickInbox(preferred: String?) throws -> String {
    let rules = ".datalith/folders.toml"
    let existing = try readFoldersToml(path: rules)
    if let existing {
      let snapshot = InboxRules(provider: self, bytes: existing)
      let inboxes = try inboxFolders(source: snapshot)
      if let first = inboxes.first { return inboxes.first { $0 == preferred } ?? first }
      // An empty directory may not have synced along with its declaration.
      if let missing = snapshot.missing.withLock({ $0 }) {
        try change(missing, options: []) { directory in
          try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        return missing
      }
    }

    let folder = "Inbox"
    let updated = try ensureInboxFoldersToml(existing: existing, folder: folder)
    if try !isFolder(path: folder) { try create(path: folder, folder: true, data: Data()) }
    if existing == nil {
      try change(".datalith", hidden: true, options: []) { directory in
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      }
    }
    try change(rules, hidden: true, options: existing == nil ? [] : .forReplacing) { file in
      if let existing {
        guard try Data(contentsOf: file) == existing else { throw VaultError.Conflict }
        try updated.write(to: file, options: .atomic)
      } else {
        try updated.write(to: file, options: .withoutOverwriting)
      }
    }
    return folder
  }
}

// Use the same snapshot for destination selection and the coordinated update.
private final class InboxRules: InboxSource {
  let provider: FolderProvider
  let bytes: Data
  let missing = Mutex<String?>(nil)

  init(provider: FolderProvider, bytes: Data) {
    self.provider = provider
    self.bytes = bytes
  }

  func readFoldersToml(path: String) throws -> Data? { bytes }
  func isFolder(path: String) throws -> Bool {
    if try provider.isFolder(path: path) { return true }
    missing.withLock { if $0 == nil { $0 = path } }
    return false
  }
}
