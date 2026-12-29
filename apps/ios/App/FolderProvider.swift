import Foundation
import Synchronization

/// File coordination and security-scoped access stay on the Apple side.
final class FolderProvider: DocumentProvider {
  static let documentationRoot = URL.cachesDirectory.appending(path: "Documentation")
  private let root: URL
  let inICloud: Bool
  let local: Bool
  var external: Bool { inICloud || !local }
  private let downloadRequired: @Sendable (URL, URLResourceValues) throws -> Bool
  private let unavailable = Mutex<[DocumentInfo]>([])
  var incompleteListing: Bool { unavailable.withLock { $0.contains(where: \.folder) } }
  var unavailableFiles: [String] {
    unavailable.withLock { $0.filter { !$0.folder && $0.canRecreate != false }.map(\.path) }
  }
  private let scoped: Bool
  let embedded: MobileCatalog?

  init(documentation: MobileCatalog) {
    downloadRequired = { _, _ in false }
    embedded = documentation
    scoped = false
    inICloud = false
    local = true
    root = Self.documentationRoot
  }

  init(root: URL, downloadRequired: (@Sendable (URL, URLResourceValues) throws -> Bool)? = nil) throws {
    embedded = nil
    scoped = root.startAccessingSecurityScopedResource()
    let home = URL(filePath: NSHomeDirectory()).resolvingSymlinksInPath().path + "/"
    local = root.resolvingSymlinksInPath().path.hasPrefix(home)
    self.downloadRequired = downloadRequired ?? { try Self.needsDownload($0, $1) }
    guard scoped || local else { throw VaultError.Unavailable }
    self.root = root
    inICloud = FileManager.default.isUbiquitousItem(at: root)
  }

  deinit { if scoped { root.stopAccessingSecurityScopedResource() } }

  func list() throws -> [DocumentInfo] {
    if embedded != nil {
      return documentationPaths().map { DocumentInfo(path: $0, folder: false) }
    }
    let entries = try coordinatedRead(root, options: external ? .immediatelyAvailableMetadataOnly : []) {
      try self.documents(in: $0, prefix: "")
    }
    let missing = entries.filter { !$0.available }
    unavailable.withLock { $0 = missing }
    return entries
  }

  func read(path: String) throws -> Data {
    if let embedded {
      if let text = documentationFile(name: path) { return Data(text.utf8) }
      return try embedded.imageBytes(path: path)
    }
    let file = try location(path)
    if external { try requireLocal(file) }
    return try coordinatedRead(file) { try Data(contentsOf: $0) }
  }

  func write(path: String, expected: Data, data: Data) throws {
    if external { try requireLocal(location(path)) }
    try change(path, options: .forReplacing) { file in
      try self.requireLocal(file)
      guard try Data(contentsOf: file) == expected else { throw VaultError.Conflict }
      try data.write(to: file, options: .atomic)
    }
  }

  func create(path: String, folder: Bool, data: Data) throws {
    try change(path, options: []) { file in
      if folder {
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
      } else {
        try data.write(to: file, options: .withoutOverwriting)
      }
    }
  }

  func rename(from: String, to: String) throws {
    let source = try location(from)
    let target = try location(to)
    let coordinator = NSFileCoordinator()
    try coordinate { error, result in
      coordinator.coordinate(
        writingItemAt: source, options: .forMoving, writingItemAt: target, options: [], error: &error
      ) { old, new in
        result = Result {
          try FileManager.default.moveItem(at: old, to: new)
          coordinator.item(at: old, didMoveTo: new)
        }
      }
    }
  }

  func delete(path: String, expected: Data?) throws {
    try change(path, options: .forDeleting) { file in
      if let expected {
        guard try Data(contentsOf: file) == expected else { throw VaultError.Conflict }
        guard unlink(file.path) == 0 else { throw VaultError.Unavailable }
      } else {
        guard rmdir(file.path) == 0 else { throw VaultError.UnlistedChildren }
      }
    }
  }

  private func location(_ path: String) throws -> URL {
    guard embedded == nil else { throw VaultError.ReadOnly }
    var url = root
    for part in path.split(separator: "/", omittingEmptySubsequences: false) {
      guard !part.isEmpty, !part.hasPrefix("."), !part.contains("\\") else { throw VaultError.Unavailable }
      url.append(path: String(part))
      if (try? url.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == true {
        throw VaultError.Unavailable
      }
    }
    return url
  }

  private func change(
    _ path: String, options: NSFileCoordinator.WritingOptions, apply: (URL) throws -> Void
  ) throws {
    let url = try location(path)
    try coordinate { error, result in
      NSFileCoordinator().coordinate(writingItemAt: url, options: options, error: &error) { file in
        result = Result { try apply(file) }
      }
    }
  }

  private func coordinate(_ execute: (inout NSError?, inout Result<Void, Error>?) -> Void) throws {
    var failure: NSError?
    var result: Result<Void, Error>?
    execute(&failure, &result)
    guard failure == nil, let result else { throw VaultError.Unavailable }
    do { try result.get() }
    catch { throw error as? VaultError ?? VaultError.Unavailable }
  }

  private func documents(in directory: URL, prefix: String) throws -> [DocumentInfo] {
    let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .fileSizeKey, .contentModificationDateKey]
    var found: [DocumentInfo] = []
    for child in try FileManager.default.contentsOfDirectory(
      at: directory, includingPropertiesForKeys: Array(keys), options: [])
    {
      try Task.checkCancellation()
      let path = prefix + child.lastPathComponent
      do {
        let values = try child.resourceValues(forKeys: keys)
        if values.isSymbolicLink == true || child.lastPathComponent.hasPrefix(".") {
          found.append(DocumentInfo(path: prefix + ".unlisted", folder: false))
        } else if values.isDirectory == true {
          let children = try documents(in: child, prefix: path + "/")
          found.append(DocumentInfo(path: path, folder: true))
          found += children
        } else {
          let modified = values.contentModificationDate.flatMap {
            Int64(exactly: ($0.timeIntervalSince1970 * 1_000_000_000).rounded())
          }
          let available = (try? listedLocally(child, values)) == true
          let size = values.fileSize.flatMap { UInt64(exactly: $0) }
          found.append(DocumentInfo(path: path, folder: false, sizeBytes: size, modifiedNs: modified,
            available: available, weakMetadata: available && size != nil && (modified ?? 0) > 0))
        }
      } catch {
        try Task.checkCancellation()
        found.append(DocumentInfo(path: path, folder: child.hasDirectoryPath, available: false, canRecreate: false))
      }
    }
    return found
  }

  // Inspect placeholder flags while listing. Provider status and errors belong to submitted transfers.
  private func listedLocally(_ file: URL, _ values: URLResourceValues) throws -> Bool {
    if external {
      var info = stat()
      if lstat(file.path, &info) == 0, info.st_flags & UInt32(SF_DATALESS) != 0 { return false }
    }
    return try !downloadRequired(file, values)
  }

  private func requireLocal(_ file: URL) throws {
    let values = try Self.refreshedValues(for: file, keys: [.fileSizeKey])
    if try downloadRequired(file, values) { throw VaultError.Unavailable }
  }

  static func downloadStatus(_ file: URL) throws -> URLResourceValues {
    try refreshedValues(for: file, keys: [.ubiquitousItemDownloadingStatusKey, .ubiquitousItemDownloadingErrorKey])
  }

  static func needsDownload(_ url: URL, _ values: URLResourceValues,
    status: (URL) throws -> URLResourceValues = downloadStatus) throws -> Bool {
    var info = stat()
    let regular = lstat(url.path, &info) == 0 && info.st_mode & S_IFMT == S_IFREG
    let dataless = regular && info.st_flags & UInt32(SF_DATALESS) != 0
    // File Provider status can require an IPC per file. Keep the full check for
    // placeholders, sparse files and metadata that changed since enumeration.
    if regular, !dataless, let size = values.fileSize, info.st_size == size, info.st_blocks > 0 || size == 0 {
      return false
    }
    let cloud = try status(url)
    if let error = cloud.ubiquitousItemDownloadingError { throw error }
    return dataless || cloud.ubiquitousItemDownloadingStatus == .notDownloaded
  }

  private func requestDownload(_ file: URL) throws {
    if inICloud {
      do { return try FileManager.default.startDownloadingUbiquitousItem(at: file) }
      catch { try Task.checkCancellation() }
    }
    // A coordinated read asks Files to materialize the item without loading a whole attachment.
    try coordinatedRead(file) { url in
      let handle = try FileHandle(forReadingFrom: url)
      defer { try? handle.close() }
      _ = try handle.read(upToCount: 1)
    }
  }

  @concurrent func materialize(_ path: String) async throws {
    try Task.checkCancellation()
    let file = try location(path)
    let values = try Self.refreshedValues(for: file, keys: [.fileSizeKey])
    if (try? listedLocally(file, values)) == true { return }
    try requestDownload(file)
    while true {
      try Task.checkCancellation()
      let current = try Self.refreshedValues(for: file, keys: [.fileSizeKey])
      if try !downloadRequired(file, current) { return }
      try await Task.sleep(for: .milliseconds(300))
    }
  }

  func download(progress: @Sendable (Int, Int) async -> Void) async throws {
    await progress(0, 0)
    let manager = FileManager.default
    let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .fileSizeKey]
    guard let entries = manager.enumerator(at: root, includingPropertiesForKeys: Array(keys),
      options: [.skipsHiddenFiles, .skipsPackageDescendants]) else { throw VaultError.Unavailable }
    var total = 0
    var pending: [URL] = []
    while let file = entries.nextObject() as? URL {
      try Task.checkCancellation()
      guard let values = try? file.resourceValues(forKeys: keys) else { continue }
      if values.isDirectory == true || values.isSymbolicLink == true { continue }
      total += 1
      if (try? downloadRequired(file, values)) != false { pending.append(file) }
    }
    await progress(total - pending.count, total)
    guard !pending.isEmpty else { return }

    try await download(pending, total: total, keys: keys, progress: progress)
  }

  private func download(_ files: [URL], total: Int, keys: Set<URLResourceKey>,
    progress: (Int, Int) async throws -> Void) async throws {
    var pending = files
    // Bound concurrent requests even when the provider handles transfers synchronously.
    var failed: Set<URL> = []
    try await withThrowingTaskGroup(of: URL?.self) { requests in
      var nextUpdate = ContinuousClock.now.advanced(by: .milliseconds(300))
      for (index, file) in files.enumerated() {
        try Task.checkCancellation()
        if index >= 8, let result = try await requests.next(), let failure = result { failed.insert(failure) }
        requests.addTask {
          try Task.checkCancellation()
          do { try self.requestDownload(file); return nil }
          catch { return file }
        }
        if .now >= nextUpdate {
          pending = try stillDownloading(pending, keys: keys, failed: &failed)
          try await progress(total - pending.count - failed.count, total)
          nextUpdate = .now.advanced(by: .milliseconds(300))
        }
      }
      for try await failure in requests { if let failure { failed.insert(failure) } }
    }
    while !pending.isEmpty {
      pending = try stillDownloading(pending, keys: keys, failed: &failed)
      try await progress(total - pending.count - failed.count, total)
      if !pending.isEmpty { try await Task.sleep(for: .milliseconds(300)) }
    }
  }

  // A download can finish between listing and showing the results, without a presenter notification.
  func followDownloads(_ skipped: [String], onArrival: () async throws -> Void) async throws {
    guard !skipped.isEmpty else { return }
    let paths = Set(skipped)
    let listed = unavailable.withLock { $0 }
    let files = listed.filter { !$0.folder && paths.contains($0.path) }.compactMap { try? location($0.path) }
    guard !files.isEmpty else { return }
    let keys: Set<URLResourceKey> = [.fileSizeKey]
    var indexed = 0
    try await download(files, total: files.count, keys: keys) { done, _ in
      guard done > indexed else { return }
      try await onArrival()
      indexed = done
    }
  }

  private func stillDownloading(_ pending: [URL], keys: Set<URLResourceKey>, failed: inout Set<URL>) throws -> [URL] {
    try pending.filter { file in
      try Task.checkCancellation()
      guard !failed.contains(file), let values = try? Self.refreshedValues(for: file, keys: keys),
        let pending = try? downloadRequired(file, values) else {
        failed.insert(file)
        return false
      }
      return pending
    }
  }

  static func refreshedValues(for file: URL, keys: Set<URLResourceKey>) throws -> URLResourceValues {
    // The enumerator's cached values can outlive the download on a background task.
    var file = file
    file.removeAllCachedResourceValues()
    return try file.resourceValues(forKeys: keys)
  }

  @concurrent func latestText(_ path: String) async throws -> String {
    let file = try location(path)
    if !local {
      // Offline and unsupported providers can still have an editable local version.
      _ = try? await FileManager.default.fetchLatestRemoteVersionOfItem(at: file)
    }
    try Task.checkCancellation()
    guard let text = String(validating: try read(path: path), as: UTF8.self) else { throw VaultError.Unavailable }
    return text
  }

  func observe(_ path: String, changes: AsyncStream<VersionObserver.Event>.Continuation) throws -> VersionObserver {
    try VersionObserver(file: location(path), changes: changes)
  }

  func conflicts(_ path: String) throws -> [CloudConflict] {
    guard inICloud else { return [] }
    let file = try location(path)
    let pending = NSFileVersion.unresolvedConflictVersionsOfItem(at: file) ?? []
    guard !pending.isEmpty else { return [] }
    let (current, source) = try coordinatedRead(file) { url in
      (try Data(contentsOf: url), CloudConflict.source(NSFileVersion.currentVersionOfItem(at: url)))
    }
    return try pending.map { version in
      let other = try coordinatedRead(version.url) { try Data(contentsOf: $0) }
      return CloudConflict(version: version, current: current, other: other,
        currentSource: source, modified: version.modificationDate)
    }
  }

  func resolve(_ conflict: CloudConflict, path: String, keepBoth: Bool, vault: MobileVault) throws {
    guard inICloud else { throw VaultError.Unavailable }
    if keepBoth && conflict.current != conflict.other {
      // The vault allocates a free name and reads the new file back before returning.
      let file = try location(path)
      guard NSFileVersion.unresolvedConflictVersionsOfItem(at: file)?.contains(conflict.version) == true,
        try read(path: path) == conflict.current else { throw VaultError.Conflict }
      _ = try vault.saveCopyBytes(path: path, data: conflict.other)
    }
    try change(path, options: []) { file in
      try self.requireLocal(file)
      let versions = NSFileVersion.unresolvedConflictVersionsOfItem(at: file) ?? []
      try conflict.resolve(replacing: !keepBoth, unresolved: versions,
        read: { try Data(contentsOf: file) },
        write: { try $0.write(to: file, options: .atomic) },
        markResolved: { $0.isResolved = true })
    }
  }

  /// A file provider can download the file during coordination.
  private func coordinatedRead<T>(_ url: URL, options: NSFileCoordinator.ReadingOptions = [], _ access: (URL) throws -> T) throws -> T {
    var failure: NSError?
    var result: Result<T, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(readingItemAt: url, options: options, error: &failure) { url in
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

/// Only the version and the bytes shown to the reader may be resolved.
struct FileConflict<Version: Equatable> {
  let version: Version
  let current: Data
  let other: Data
  var currentSource = ""
  var modified: Date?

  func sameVersion(as otherPair: Self) -> Bool {
    version == otherPair.version && modified == otherPair.modified && other == otherPair.other
  }

  func matches(draft: String?) -> Bool {
    guard let draft else { return true }
    return current.elementsEqual(draft.utf8)
  }

  func resolve(replacing: Bool, unresolved: [Version], read: () throws -> Data,
    write: (Data) throws -> Void, markResolved: (Version) -> Void
  ) throws {
    guard unresolved.contains(version), try read() == current else { throw VaultError.Conflict }
    if replacing && current != other {
      try write(other)
      do {
        guard try read() == other else { throw VaultError.Unavailable }
      } catch {
        // Still inside the coordinated write, restore the original if verification failed.
        try write(current)
        throw error
      }
    }
    markResolved(version)
  }

  var passages: (String, String) {
    let a = String(decoding: current, as: UTF8.self)
    let b = String(decoding: other, as: UTF8.self)
    let common = a.commonPrefix(with: b, options: .literal)
    return (passage(a, after: common), passage(b, after: common))
  }

  private func passage(_ text: String, after prefix: String) -> String {
    let context = prefix.suffix(18).split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).last
    let start = text.index(text.startIndex, offsetBy: prefix.count - (context?.count ?? 0))
    let rest = text[start...]
    let lines = rest.prefix(72).split(maxSplits: 3, omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    let sample = lines.prefix(3).joined(separator: "\n")
    return (start == text.startIndex ? "" : "…") + sample + (sample.count < rest.count ? "…" : "")
  }
}

typealias CloudConflict = FileConflict<NSFileVersion>

extension FileConflict where Version == NSFileVersion {
  static func source(_ version: NSFileVersion?) -> String {
    let time = version?.modificationDate?.formatted(date: .omitted, time: .standard)
    return [version?.localizedNameOfSavingComputer, time].compactMap { $0 }.joined(separator: " · ")
  }
}

final class VersionObserver: NSObject, NSFilePresenter {
  enum Event {
    case change, gain, versions, lost(NSFileVersion)

    func pending<T>(_ read: () async throws -> [T]) async throws -> [T] {
      // A gain notification can precede the version in the unresolved list.
      let first = try await read()
      guard case .gain = self, first.isEmpty else { return first }
      for delay in [200, 400, 800, 1600] {
        try await Task.sleep(for: .milliseconds(delay))
        let list = try await read()
        if !list.isEmpty { return list }
      }
      return []
    }
  }

  let presentedItemURL: URL?
  let presentedItemOperationQueue = OperationQueue()
  private let changes: AsyncStream<VersionObserver.Event>.Continuation

  init(file: URL, changes: AsyncStream<VersionObserver.Event>.Continuation) {
    presentedItemURL = file
    self.changes = changes
    presentedItemOperationQueue.maxConcurrentOperationCount = 1
  }

  func presentedItemDidGain(_ version: NSFileVersion) { changes.yield(.gain) }
  func presentedItemDidLose(_ version: NSFileVersion) { changes.yield(.lost(version)) }
  func presentedItemDidChange() { changes.yield(.change) }
  func presentedItemDidResolveConflict(_ version: NSFileVersion) { changes.yield(.versions) }
}
