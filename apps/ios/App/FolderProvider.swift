import Foundation
import Synchronization

/// File coordination and security-scoped access stay on the Apple side.
final class FolderProvider: DocumentProvider {
  static let documentationRoot = URL.cachesDirectory.appending(path: "Documentation")
  private let root: URL
  let inICloud, local: Bool
  var external: Bool { inICloud || !local }
  private let downloadRequired: @Sendable (URL, URLResourceValues) throws -> Bool
  let listing = Mutex<(@Sendable ([DocumentInfo]) throws -> Void)?>(nil)
  let unavailable = Mutex<[DocumentInfo]>([])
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
    if embedded != nil { return documentationPaths().map { DocumentInfo(path: $0, folder: false) } }
    let publish = listing.withLock { value in defer { value = nil }; return value }
    let entries = try coordinatedRead(root, options: external ? .immediatelyAvailableMetadataOnly : []) {
      try self.documents(in: $0, prefix: "", publish: publish)
    }
    unavailable.withLock { $0 = entries.filter { !$0.available } }
    return entries
  }

  func listChildren(parent: String) throws -> [DocumentInfo] {
    let directory = parent.isEmpty ? root : try location(parent)
    return try coordinatedRead(directory, options: external ? .immediatelyAvailableMetadataOnly : []) {
      try self.documents(in: $0, prefix: parent.isEmpty ? "" : parent + "/", publish: nil, recursive: false)
    }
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
      if folder { try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false) }
      else { try data.write(to: file, options: .withoutOverwriting) }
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

  func location(_ path: String, hidden: Bool = false) throws -> URL {
    guard embedded == nil else { throw VaultError.ReadOnly }
    var url = root
    for part in path.split(separator: "/", omittingEmptySubsequences: false) {
      guard !["", ".", ".."].contains(part), hidden || !part.hasPrefix("."), !part.contains("\\") else { throw VaultError.Unavailable }
      url.append(path: String(part))
      if (try? url.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == true {
        throw VaultError.Unavailable
      }
    }
    return url
  }

  func change(
    _ path: String, hidden: Bool = false, options: NSFileCoordinator.WritingOptions, apply: (URL) throws -> Void
  ) throws {
    let url = try location(path, hidden: hidden)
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

  private func documents(in directory: URL, prefix: String, publish: (@Sendable ([DocumentInfo]) throws -> Void)?, recursive: Bool = true) throws -> [DocumentInfo] {
    var found: [DocumentInfo] = []
    var nested: [(Int, URL)] = []
    for child in try FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: Array(Self.listedKeys)) {
      try Task.checkCancellation()
      let path = prefix + child.lastPathComponent
      do {
        let values = try child.resourceValues(forKeys: Self.listedKeys)
        if values.isSymbolicLink == true || child.lastPathComponent.hasPrefix(".") {
          found.append(DocumentInfo(path: prefix + ".unlisted", folder: false))
        } else if values.isDirectory == true {
          if recursive { nested.append((found.count, child)) }
          found.append(DocumentInfo(path: path, folder: true))
        } else {
          found.append(fileInfo(child, path: path, values))
        }
      } catch {
        try Task.checkCancellation()
        found.append(DocumentInfo(path: path, folder: child.hasDirectoryPath, available: false, canRecreate: false))
      }
    }
    try publish?(found)
    for (index, child) in nested {
      let path = found[index].path
      do { found += try documents(in: child, prefix: path + "/", publish: publish) }
      catch is CancellationError { throw CancellationError() }
      catch { found[index] = DocumentInfo(path: path, folder: true, available: false, canRecreate: false) }
    }
    return found
  }

  static let listedKeys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .fileSizeKey, .contentModificationDateKey, .creationDateKey]
  func fileInfo(_ file: URL, path: String, _ values: URLResourceValues) -> DocumentInfo {
    let nanos = { (date: Date) in Int64(exactly: (date.timeIntervalSince1970 * 1_000_000_000).rounded()) }
    let modified = values.contentModificationDate.flatMap(nanos)
    let available = (try? listedLocally(file, values)) == true
    let size = values.fileSize.flatMap { UInt64(exactly: $0) }
    let generation = available ? (try? file.resourceValues(forKeys: [.generationIdentifierKey]).generationIdentifier as? Data) : nil
    return DocumentInfo(path: path, folder: false, sizeBytes: size, modifiedNs: modified, revision: generation?.base64EncodedString(),
      available: available, weakMetadata: available && size != nil && (modified ?? 0) > 0, createdNs: values.creationDate.flatMap(nanos))
  }
  private func listedLocally(_ file: URL, _ values: URLResourceValues) throws -> Bool {
    if external {
      var info = stat()
      if lstat(file.path, &info) == 0, info.st_flags & UInt32(SF_DATALESS) != 0 { return false }
    }
    return try !downloadRequired(file, values)
  }
  @concurrent func available(_ path: String) async -> Bool { (try? requireLocal(location(path))) != nil }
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

  var downloads: DownloadBatch {
    DownloadBatch(request: { try await self.requestDownload($0, foreground: $1) }, available: { file in
      if self.inICloud {
        var info = stat()
        if lstat(file.path, &info) == 0, info.st_flags & UInt32(SF_DATALESS) != 0 { return false }
      }
      return try !self.downloadRequired(file, Self.refreshedValues(for: file, keys: [.fileSizeKey]))
    })
  }

  @concurrent private func requestDownload(_ path: String, foreground: Bool) async throws -> URL {
    try Task.checkCancellation()
    let file = try location(path)
    if inICloud && !foreground {
      do {
        try FileManager.default.startDownloadingUbiquitousItem(at: file)
        return file
      } catch { try Task.checkCancellation() }
    }
    // A user-initiated coordinated read goes directly to Files even if bulk requests are queued.
    try coordinatedRead(file) { url in
      let handle = try FileHandle(forReadingFrom: url)
      defer { try? handle.close() }
      _ = try handle.read(upToCount: 1)
    }
    return file
  }

  // A download can finish between listing and showing the results, without a presenter notification.
  func followDownloads(_ skipped: [String], onArrival: () async throws -> Void) async throws {
    guard !skipped.isEmpty else { return }
    let missing = Set(unavailableFiles)
    try await downloads.run(skipped.filter(missing.contains)) { arrived, _ in
      if !arrived.isEmpty { try await onArrival() }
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
  func coordinatedRead<T>(_ url: URL, options: NSFileCoordinator.ReadingOptions = [], _ access: (URL) throws -> T) throws -> T {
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

struct DownloadBatch: Sendable {
  let request: @Sendable (String, Bool) async throws -> URL
  let available: @Sendable (URL) throws -> Bool

  private actor Submitted {
    private var files: [String: URL] = [:]
    private var failed: Set<String> = []

    func accept(_ path: String, _ file: URL?) {
      if let file { files[path] = file } else { failed.insert(path) }
    }

    func take() -> ([String: URL], Set<String>) {
      defer { files = [:]; failed = [] }
      return (files, failed)
    }
  }

  static let window = 100

  // Keep eight provider calls active at most, even if a provider downloads synchronously.
  private func submit(_ paths: AsyncStream<String>, to inbox: Submitted) async throws {
    try await withThrowingTaskGroup(of: Void.self) { group in
      var slots = 8
      for await path in paths {
        if slots == 0 { try await group.next() } else { slots -= 1 }
        try Task.checkCancellation()
        group.addTask {
          let file = try? await request(path, false)
          try Task.checkCancellation()
          await inbox.accept(path, file)
        }
      }
      try await group.waitForAll()
    }
  }

  @concurrent func run(_ paths: [String], update: @MainActor (Set<String>, Set<String>) async throws -> Void) async throws {
    let inbox = Submitted()
    let queue = AsyncStream<String>.makeStream()
    async let requests: Void = submit(queue.stream, to: inbox)
    var next = paths.makeIterator()
    func refill(_ count: Int) {
      for _ in 0..<count {
        guard let path = next.next() else { break }
        queue.continuation.yield(path)
      }
    }
    refill(Self.window)
    var pending: [String: URL] = [:]
    var remaining = paths.count
    while remaining > 0 {
      try await Task.sleep(for: .milliseconds(300))
      let (files, rejected) = await inbox.take()
      pending.merge(files) { _, file in file }
      var failed = rejected
      var arrived = Set<String>()
      for (path, file) in pending {
        try Task.checkCancellation()
        do {
          if try available(file) { arrived.insert(path) }
        } catch { failed.insert(path) }
      }
      if arrived.isEmpty && failed.isEmpty { continue }
      for path in arrived.union(failed) { pending[path] = nil }
      let completed = arrived.count + failed.count
      remaining -= completed
      refill(completed)
      try await update(arrived, failed)
    }
    queue.continuation.finish()
    try await requests
  }

  @concurrent func open(_ path: String) async throws {
    let file = try await request(path, true)
    try Task.checkCancellation()
    while try !available(file) { try await Task.sleep(for: .milliseconds(300)) }
  }
}
