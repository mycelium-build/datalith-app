import Foundation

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
}
