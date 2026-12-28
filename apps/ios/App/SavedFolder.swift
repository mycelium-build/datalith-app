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
    var stale = false
    return try URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &stale)
  }

  private static var defaults: UserDefaults {
    #if DATALITH_SHARE
    UserDefaults(suiteName: "group.build.mycelium.datalith.duo") ?? .standard
    #else
    .standard
    #endif
  }

  static var recent: [Self] {
    guard let data = defaults.data(forKey: "recentFolders") ?? UserDefaults.standard.data(forKey: "recentFolders") else { return [] }
    return (try? PropertyListDecoder().decode([Self].self, from: data)) ?? []
  }

  static func save(_ items: [Self]) throws {
    defaults.set(try PropertyListEncoder().encode(items), forKey: "recentFolders")
  }
}
