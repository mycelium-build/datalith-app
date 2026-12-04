import Foundation

/// The services only iOS gives the core (architecture §2.2): a vault grant is a security-scoped
/// bookmark, base64-encoded. Called from the core's IO lanes, never from the main thread.
final class IosPlatform: Platform, @unchecked Sendable {
  private struct Live {
    let url: URL
    let scoped: Bool
  }

  private let lock = NSLock()
  private var live: [String: Live] = [:]

  /// The grant of the folder `url`: its bookmark, as the core keeps it in `prefs.json`.
  static func grant(for url: URL) throws -> String {
    try url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
      .base64EncodedString()
  }

  /// The folder a grant names, without access to it: nil when the bookmark no longer resolves.
  static func folder(of grant: String) -> URL? {
    guard let data = Data(base64Encoded: grant) else { return nil }
    var stale = false
    return try? URL(
      resolvingBookmarkData: data, options: [.withoutUI], relativeTo: nil,
      bookmarkDataIsStale: &stale)
  }

  /// The folder the core holds open for `grant`, while it does.
  func url(of grant: String) -> URL? {
    lock.lock()
    defer { lock.unlock() }
    return live[grant]?.url
  }

  /// The folder of the vault the core holds open (one at a time, §6), if it is a folder.
  var openFolder: URL? {
    lock.lock()
    defer { lock.unlock() }
    return live.values.first?.url
  }

  func resolveVault(grant: String) throws -> VaultAccess {
    guard let url = Self.folder(of: grant) else {
      throw PlatformError.Failed(reason: grant)
    }
    let scoped = url.startAccessingSecurityScopedResource()
    var folder: ObjCBool = false
    guard FileManager.default.fileExists(atPath: url.path, isDirectory: &folder), folder.boolValue
    else {
      if scoped { url.stopAccessingSecurityScopedResource() }
      throw PlatformError.Failed(reason: url.path)
    }
    lock.lock()
    let previous = live.updateValue(Live(url: url, scoped: scoped), forKey: grant)
    lock.unlock()
    if let previous, previous.scoped { previous.url.stopAccessingSecurityScopedResource() }
    return .folder(path: url.path)
  }

  func releaseVault(grant: String) {
    lock.lock()
    let released = live.removeValue(forKey: grant)
    lock.unlock()
    if let released, released.scoped { released.url.stopAccessingSecurityScopedResource() }
  }

  func today() -> String {
    let format = DateFormatter()
    format.calendar = Calendar(identifier: .iso8601)
    format.locale = Locale(identifier: "en_US_POSIX")
    format.timeZone = .current
    format.dateFormat = "yyyy-MM-dd"
    return format.string(from: Date())
  }
}
