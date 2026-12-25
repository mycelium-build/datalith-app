import Foundation

/// Gives the core read access to the folder the user picked. It never writes.
final class FolderProvider: DocumentProvider {
  private let root: URL
  let inICloud: Bool

  init(root: URL) throws {
    guard root.startAccessingSecurityScopedResource() else { throw VaultError.Unavailable }
    self.root = root
    inICloud = FileManager.default.isUbiquitousItem(at: root)
  }

  deinit { root.stopAccessingSecurityScopedResource() }

  func list() throws -> [DocumentInfo] {
    try coordinatedRead(root) { try self.documents(in: $0, prefix: "") }
  }

  func read(path: String) throws -> Data {
    try coordinatedRead(root.appending(path: path)) { try Data(contentsOf: $0) }
  }

  func write(path: String, expected: Data, data: Data) throws { throw VaultError.ReadOnly }
  func create(path: String, folder: Bool, data: Data) throws { throw VaultError.ReadOnly }
  func rename(from: String, to: String) throws { throw VaultError.ReadOnly }
  func delete(path: String, expected: Data?) throws { throw VaultError.ReadOnly }

  private func documents(in directory: URL, prefix: String) throws -> [DocumentInfo] {
    let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey]
    var found: [DocumentInfo] = []
    for child in try FileManager.default.contentsOfDirectory(
      at: directory, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles)
    {
      // Listing a folder that is still in iCloud can take minutes.
      try Task.checkCancellation()
      let values = try child.resourceValues(forKeys: keys)
      if values.isSymbolicLink == true { continue }
      let path = prefix + child.lastPathComponent
      let folder = values.isDirectory == true
      found.append(DocumentInfo(path: path, folder: folder))
      if folder { found += try documents(in: child, prefix: path + "/") }
    }
    return found
  }

  /// Waits for iCloud to bring the file down when it is not on the phone.
  private func coordinatedRead<T>(_ url: URL, _ access: (URL) throws -> T) throws -> T {
    var failure: NSError?
    var result: Result<T, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(readingItemAt: url, error: &failure) { url in
      result = Result { try access(url) }
    }
    do {
      if let failure { throw failure }
      return try result.get()
    } catch {
      // The core only knows its own errors.
      throw error as? VaultError ?? VaultError.Unavailable
    }
  }
}
