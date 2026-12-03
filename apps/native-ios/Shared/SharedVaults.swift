import Foundation

/// A recent vault as the core keeps it in `prefs.json`: its grant (a security-scoped bookmark,
/// base64) is its id.
struct SavedVault: Identifiable {
  let id: String
  let name: String

  func resolve() throws -> URL {
    guard let bookmark = Data(base64Encoded: id) else { throw CocoaError(.fileReadCorruptFile) }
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

/// The recent vaults and the open one, read from the core's `prefs.json` in the App Group
/// container, which the app and the share extension both reach. The core writes it atomically;
/// this side only reads.
struct SharedVaults {
  let recent: [SavedVault]
  let current: String?

  static let group = "group.build.mycelium.datalith.native"

  /// The core's `AppConfig.data_dir`: the App Group container, so the extension reads the same
  /// `prefs.json` (architecture §2.5).
  static var dataDirectory: URL {
    let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    let base =
      shared
      ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    return base.appendingPathComponent("core", isDirectory: true)
  }

  private struct Prefs: Decodable {
    struct Recent: Decodable {
      let grant: String
      let name: String
    }
    struct Open: Decodable {
      let kind: String
      let grant: String?
    }
    let recentVaults: [Recent]?
    let openVault: Open?

    enum CodingKeys: String, CodingKey {
      case recentVaults = "recent_vaults"
      case openVault = "open_vault"
    }
  }

  static func load() -> Self {
    guard let data = try? Data(contentsOf: dataDirectory.appendingPathComponent("prefs.json")),
      let prefs = try? JSONDecoder().decode(Prefs.self, from: data)
    else { return Self(recent: [], current: nil) }
    return Self(
      recent: (prefs.recentVaults ?? []).map { SavedVault(id: $0.grant, name: $0.name) },
      current: prefs.openVault?.grant)
  }
}
