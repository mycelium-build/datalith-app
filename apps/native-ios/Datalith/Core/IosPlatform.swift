import Foundation
import os

/// The services only iOS gives the core (architecture §2.2): a vault grant is a security-scoped
/// bookmark, base64-encoded. Called from the core's IO lanes, never from the main thread.
final class IosPlatform: Platform, @unchecked Sendable {
  private struct Live {
    let url: URL
    let scoped: Bool
  }

  private let lock = NSLock()
  private var live: [String: Live] = [:]
  /// Files whose download was asked for already: iCloud is asked once per file.
  private var requested: Set<String> = []
  private static let vaultLog = Logger(subsystem: "build.mycelium.datalith.core", category: "vault")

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

  /// The files of `paths` iCloud keeps only in the cloud, whose download it starts: a dataless file
  /// (current systems: the file is there, its content is not) or a hidden `.Name.icloud`
  /// placeholder (earlier systems). All are asked for at once, so iCloud fetches them in parallel,
  /// instead of each read waiting for its own download.
  func download(paths: [String]) -> [String] {
    let pending = paths.filter { !Self.isLocal(URL(fileURLWithPath: $0)) }
    lock.lock()
    let asks = pending.filter { requested.insert($0).inserted }
    if pending.isEmpty { requested.removeAll() }
    lock.unlock()
    for path in asks {
      do {
        try FileManager.default.startDownloadingUbiquitousItem(at: URL(fileURLWithPath: path))
      } catch {
        Self.vaultLog.error("download refused: \(error.localizedDescription, privacy: .public)")
      }
    }
    return pending
  }

  /// Whether the content of the file at `url` is on the device. A file that is neither there nor
  /// stands as a placeholder is gone: nothing to wait for.
  static func isLocal(_ url: URL) -> Bool {
    let manager = FileManager.default
    guard manager.fileExists(atPath: url.path) else {
      let placeholder = url.deletingLastPathComponent()
        .appendingPathComponent(".\(url.lastPathComponent).icloud")
      return !manager.fileExists(atPath: placeholder.path)
    }
    // `SF_DATALESS`: the file provider holds the content elsewhere. Reading its flags fetches nothing.
    var info = stat()
    if lstat(url.path, &info) == 0, info.st_flags & 0x4000_0000 != 0 { return false }
    let status = try? url.resourceValues(forKeys: [.ubiquitousItemDownloadingStatusKey])
      .ubiquitousItemDownloadingStatus
    return status != .notDownloaded
  }

  func log(message: String) {
    Self.vaultLog.info("\(message, privacy: .public)")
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
