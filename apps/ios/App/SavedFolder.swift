import Foundation

struct SavedFolder: Codable, Identifiable, Hashable {
  let id: String
  let name: String
  let cloud: Bool
  let bookmark: Data

  init(_ url: URL, cloud: Bool) throws {
    id = url.standardizedFileURL.path
    name = url.lastPathComponent
    self.cloud = cloud
    bookmark = try url.bookmarkData(options: .minimalBookmark)
  }

  func resolve() throws -> URL {
    try Self.resolve(bookmark)
  }

  static func resolve(_ bookmark: Data) throws -> URL {
    var stale = false
    let url = try URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &stale)
    if isTrashed(url) { throw CocoaError(.fileNoSuchFile, userInfo: [NSURLErrorKey: url]) }
    return url
  }

  // Files can reopen the last directory in Recently Deleted, even via the picker.
  static func isTrashed(_ url: URL) -> Bool {
    url.pathComponents.contains { $0 == ".Trash" || $0 == ".Trashes" }
  }

  static let restoreMessage = "This folder is in Recently Deleted. Restore it in Files first."

  static func recovery(for error: Error) -> String? {
    guard let url = (error as NSError).userInfo[NSURLErrorKey] as? URL, isTrashed(url) else { return nil }
    return restoreMessage
  }

  private static let defaults = UserDefaults(suiteName: "group.build.mycelium.datalith.duo") ?? .standard

  static var recent: [Self] {
    let shared = defaults.data(forKey: "recentFolders")
    guard let data = shared ?? UserDefaults.standard.data(forKey: "recentFolders"),
      let items = try? PropertyListDecoder().decode([Self].self, from: data)
    else { return [] }
    // Make pre-extension bookmarks available to the first share after updating.
    if shared == nil { defaults.set(data, forKey: "recentFolders") }
    return items
  }

  static func save(_ items: [Self]) throws {
    defaults.set(try PropertyListEncoder().encode(items), forKey: "recentFolders")
  }
}
