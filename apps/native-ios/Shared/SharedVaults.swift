import Foundation

struct SavedVault: Codable, Identifiable {
  let id: String
  let name: String
  let bookmark: Data

  func resolve() throws -> URL {
    var stale = false
    let url = try URL(
      resolvingBookmarkData: bookmark, options: [.withoutUI],
      relativeTo: nil, bookmarkDataIsStale: &stale)
    guard !stale else { throw CocoaError(.fileReadNoSuchFile) }
    return url
  }
  var availableURL: URL? {
    guard let url = try? resolve() else { return nil }
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    return (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true ? url : nil
  }

  var available: Bool { availableURL != nil }
}

/// The app publishes the selection and its bookmarks together so the extension
/// always reads one complete snapshot, including after upgrading an existing app.
struct SharedVaults: Codable {
  let recent: [SavedVault]
  let current: String?

  private static let group = "group.build.mycelium.datalith.native"
  private static let key = "shareDestinations"

  static func load() -> Self {
    guard let data = UserDefaults(suiteName: group)?.data(forKey: key),
      let saved = try? JSONDecoder().decode(Self.self, from: data)
    else { return Self(recent: [], current: nil) }
    return saved
  }

  func publish() {
    UserDefaults(suiteName: Self.group)?.set(try? JSONEncoder().encode(self), forKey: Self.key)
  }
}
