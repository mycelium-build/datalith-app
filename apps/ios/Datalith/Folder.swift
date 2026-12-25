import Foundation
import os

protocol ConflictVersion: AnyObject {
  var url: URL { get }
  var isResolved: Bool { get set }
}

extension NSFileVersion: ConflictVersion {}

struct CloudItem: Sendable {
  var status: URLUbiquitousItemDownloadingStatus?
  var conflicts: Bool?
  var size: Int?
  var modified: Date?

  static let keys: Set<URLResourceKey> = [
    .ubiquitousItemDownloadingStatusKey, .ubiquitousItemHasUnresolvedConflictsKey,
    .fileSizeKey, .contentModificationDateKey,
  ]

  static func metadata(_ url: URL) throws -> CloudItem {
    let values = try url.resourceValues(forKeys: keys)
    return CloudItem(
      status: values.ubiquitousItemDownloadingStatus,
      conflicts: values.ubiquitousItemHasUnresolvedConflicts, size: values.fileSize,
      modified: values.contentModificationDate)
  }
}

final class Folder: DocumentProvider {
  struct Stage: Codable {
    let path: String
    let name: String
    let device: dev_t
    let inode: ino_t
    let birthSeconds: Int
    let birthNanoseconds: Int
    let bytes: Data
    private var reservation: Bool?

    init(reserving path: String, parent: URL) throws {
      let fd = open(parent.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
      guard fd >= 0 else { throw VaultError.Unavailable }
      defer { close(fd) }
      try self.init(path: path, name: ".datalith-" + UUID().uuidString, descriptor: fd, bytes: Data())
      reservation = true
    }

    private func matches(_ info: stat) -> Bool {
      info.st_dev == device && info.st_ino == inode
        && info.st_birthtimespec.tv_sec == birthSeconds && info.st_birthtimespec.tv_nsec == birthNanoseconds
    }

    func owns(_ info: stat, parent: URL) -> Bool {
      guard reservation == true else { return matches(info) }
      var directory = stat()
      // Only an empty file can predate the second checkpoint, which records its own inode.
      return UUID(uuidString: String(name.dropFirst(".datalith-".count))) != nil
        && info.st_size == 0 && lstat(parent.path, &directory) == 0 && matches(directory)
    }

    init(path: String, name: String, descriptor: Int32, bytes: Data) throws {
      var info = stat()
      guard fstat(descriptor, &info) == 0 else { throw VaultError.Unavailable }
      self.path = path
      self.name = name
      self.device = info.st_dev
      self.inode = info.st_ino
      self.birthSeconds = info.st_birthtimespec.tv_sec
      self.birthNanoseconds = info.st_birthtimespec.tv_nsec
      self.bytes = bytes
    }
  }

  let root: URL
  private let exclusiveRenaming: Bool?
  private let stageRecord: URL?
  private let shareDirectory: URL?

  private let localRoot = OSAllocatedUnfairLock<URL?>(initialState: nil)
  var isLocal: Bool { localRoot.withLock { $0 != nil } }
  let rootUbiquity: @Sendable (URL) throws -> Bool?
  private let itemMetadata: @Sendable (URL) throws -> CloudItem
  private let requestDownload: @Sendable (URL) throws -> Void

  private func cloud(_ item: URL) throws -> CloudItem {
    try isLocal ? CloudItem() : itemMetadata(item)
  }

  private func available(_ item: URL) throws -> Bool { try cloud(item).status != .notDownloaded }

  init(
    root: URL, stageRecord: URL? = nil, shareDirectory: URL? = nil,
    exclusiveRenaming: (URL) -> Bool? = Folder.volumeCapability,
    available: (@Sendable (URL) throws -> Bool)? = nil,
    rootUbiquity: (@Sendable (URL) throws -> Bool?)? = nil,
    cloud: (@Sendable (URL) throws -> CloudItem)? = nil,
    requestDownload: @escaping @Sendable (URL) throws -> Void = {
      try FileManager.default.startDownloadingUbiquitousItem(at: $0)
    }
  ) {
    self.rootUbiquity = rootUbiquity ?? { url in
      // An injected provider owns its availability and conflict checks.
      guard available == nil && cloud == nil else { return nil }
      // Local directories can omit the key. A failed resource query must still propagate.
      let values = try url.resourceValues(forKeys: [.isDirectoryKey, .isUbiquitousItemKey])
      return values.isUbiquitousItem ?? FileManager.default.isUbiquitousItem(at: url)
    }
    self.itemMetadata = { item in
      if let available, try !available(item) { return CloudItem(status: .notDownloaded) }
      return try cloud?(item) ?? CloudItem.metadata(item)
    }
    self.requestDownload = requestDownload
    self.root = root
    self.exclusiveRenaming = exclusiveRenaming(root)
    self.stageRecord = stageRecord
    self.shareDirectory = shareDirectory
    refreshStorage()
    if let stageRecord { recoverStage(stageRecord) }
  }

  func refreshStorage() {
    // Require an existing directory on a local volume and reject redirectable links.
    var url = root.resolvingSymlinksInPath()
    url.removeAllCachedResourceValues()
    let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .volumeIsLocalKey])
    var original = root
    original.removeAllCachedResourceValues()
    let link = try? original.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink
    let confirmed = values?.isDirectory == true && link == false
      && values?.volumeIsLocal == true && (try? rootUbiquity(url)) == false
    let resolved = confirmed ? url : nil
    localRoot.withLock { $0 = resolved }
  }

  private func recoverStage(_ record: URL) {
    guard let contents = try? Data(contentsOf: record),
      let stage = try? JSONDecoder().decode(Stage.self, from: contents),
      stage.name.hasPrefix(".datalith-"), !stage.name.contains("/"),
      let parent = try? url(stage.path).deletingLastPathComponent()
    else { return }
    let file = parent.appending(component: stage.name)
    var error: NSError?
    NSFileCoordinator().coordinate(writingItemAt: file, options: .forDeleting, error: &error) {
      item in
      guard item.standardizedFileURL == file.standardizedFileURL,
        let metadata = try? item.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey]),
        metadata.isRegularFile == true, metadata.isSymbolicLink == false,
        (try? checkWritable(item)) != nil
      else { return }
      let fd = open(item.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_EXLOCK)
      guard fd >= 0 else { return }
      let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      defer { try? handle.close() }
      var info = stat()
      var final = stat()
      guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
        info.st_nlink == 1, stage.owns(info, parent: parent),
        info.st_size <= stage.bytes.count,
        let partial = try? handle.read(upToCount: stage.bytes.count + 1) ?? Data(),
        stage.bytes.starts(with: partial),
        lstat(item.path, &final) == 0, info.st_dev == final.st_dev, info.st_ino == final.st_ino,
        unlink(item.path) == 0
      else { return }
      try? FileManager.default.removeItem(at: record)
    }
  }

  private static func volumeCapability(_ root: URL) -> Bool? {
    try? root.resourceValues(forKeys: [.volumeSupportsExclusiveRenamingKey])
      .volumeSupportsExclusiveRenaming
  }
  deinit { root.stopAccessingSecurityScopedResource() }

  private func url(_ path: String) throws -> URL {
    let parts = path.components(separatedBy: "/")
    guard let leaf = parts.last,
      !parts.contains(where: {
        $0.isEmpty || $0.hasPrefix(".") || $0.contains("\0") || $0.contains("\\")
      })
    else { throw VaultError.Unavailable }
    var parent = root
    for part in parts.dropLast() {
      parent.append(component: part)
      let info = try parent.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
      guard info.isDirectory == true, info.isSymbolicLink == false else {
        throw VaultError.Unavailable
      }
    }
    // A missing leaf can retain /private even when the existing root resolves without it.
    let base = root.resolvingSymlinksInPath().path
    let resolved = parent.resolvingSymlinksInPath().path
    guard resolved == base || resolved.hasPrefix(base + "/") else { throw VaultError.Unavailable }
    let item = parent.appending(component: leaf)
    var info = stat()
    if lstat(item.path, &info) == 0 {
      guard info.st_mode & S_IFMT != S_IFLNK else { throw VaultError.Unavailable }
    } else if errno != ENOENT {
      throw VaultError.Unavailable
    }
    return item
  }

  private func coordinatedRead<T>(_ item: URL, access: (URL) throws -> T) throws -> T {
    var coordination: NSError?
    var result: Result<T, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      readingItemAt: item, options: .withoutChanges, error: &coordination
    ) { url in
      result = Result { try access(url) }
    }
    if let coordination { throw coordination }
    return try result.get()
  }

  private static func unresolved(_ url: URL) throws -> [ConflictVersion] {
    let metadata = try url.resourceValues(forKeys: [.ubiquitousItemHasUnresolvedConflictsKey])
    guard metadata.ubiquitousItemHasUnresolvedConflicts == true else { return [] }
    return NSFileVersion.unresolvedConflictVersionsOfItem(at: url) ?? []
  }

  func preserveVersions(
    in session: MobileVault, paths: [String],
    versions: (URL) throws -> [ConflictVersion] = Folder.unresolved
  ) -> (copies: [String], failed: [String]) {
    var copies = [String]()
    var failed = [String]()
    for path in paths {
      do {
        let conflicts = try versions(url(path))
        for version in conflicts where !version.isResolved {
          do {
            let data = try coordinatedRead(version.url) { try Data(contentsOf: $0) }
            copies.append(try session.saveCopyBytes(path: path, data: data))
            version.isResolved = true
          } catch { failed.append(path) }
        }
      } catch { failed.append(path) }
    }
    return (copies, failed)
  }

  private func document(_ item: URL, path: String, localFolder: Bool) -> DocumentInfo {
    let metadata = localFolder ? CloudItem() : try? itemMetadata(item)
    let local = metadata != nil && metadata?.status != .notDownloaded
    var entry = DocumentInfo(
      path: path, folder: false, available: local, canRecreate: exclusiveRenaming)
    if let metadata, let status = metadata.status {
      if status == .downloaded { try? requestDownload(item) }
      if status == .current, metadata.conflicts == false,
        let size = metadata.size, size >= 0, let modified = metadata.modified,
        (1...9_223_372_035).contains(modified.timeIntervalSince1970)
      {
        entry.sizeBytes = UInt64(size)
        entry.modifiedNs = Int64(modified.timeIntervalSince1970 * 1_000_000_000)
        entry.weakMetadata = true
      }
      return entry
    }
    // The generation covers in-place changes. It is only meaningful on the same volume and inode.
    var info = stat()
    guard local, localFolder || !FileManager.default.isUbiquitousItem(at: item),
      let values = try? item.resourceValues(forKeys: [.generationIdentifierKey, .volumeIsLocalKey]),
      values.volumeIsLocal == true,
      let generation = values.generationIdentifier as? Data, !generation.isEmpty,
      lstat(item.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_size >= 0,
      (1..<Int64.max / 1_000_000_000).contains(Int64(info.st_mtimespec.tv_sec))
    else { return entry }
    entry.sizeBytes = UInt64(info.st_size)
    entry.modifiedNs =
      Int64(info.st_mtimespec.tv_sec) * 1_000_000_000 + Int64(info.st_mtimespec.tv_nsec)
    entry.revision =
      "\(info.st_dev):\(info.st_ino):\(info.st_ctimespec.tv_sec):\(info.st_ctimespec.tv_nsec):"
      + generation.base64EncodedString()
    return entry
  }

  func list() throws -> [DocumentInfo] {
    try coordinatedRead(root) { root in
      var entries: [DocumentInfo] = []
      let localFolder = localRoot.withLock { $0 } == root.resolvingSymlinksInPath()
      let keys: Set<URLResourceKey> = [.isDirectoryKey, .isSymbolicLinkKey, .isRegularFileKey, .isHiddenKey]
      // Foundation caches prefetched values on each returned URL. Keep the
      // optional provider metadata out of the mandatory directory checks.
      let prefetched = Array(localFolder ? keys : keys.union(CloudItem.keys))
      func visit(_ dir: URL, prefix: String) throws {
        for child in try FileManager.default.contentsOfDirectory(
          at: dir, includingPropertiesForKeys: prefetched, options: [])
        {
          let info = try child.resourceValues(forKeys: keys)
          let path = prefix + child.lastPathComponent
          if child.lastPathComponent.hasPrefix(".") {
            entries.append(DocumentInfo(path: path, folder: info.isDirectory == true))
            continue
          }
          if info.isHidden == true || info.isSymbolicLink == true
            || (info.isRegularFile != true && info.isDirectory != true)
          {
            entries.append(DocumentInfo(path: prefix + ".unlisted", folder: false))
            continue
          }
          if info.isDirectory == true {
            entries.append(DocumentInfo(path: path, folder: true, canRecreate: exclusiveRenaming))
            try visit(child, prefix: path + "/")
          } else if info.isRegularFile == true {
            entries.append(document(child, path: path, localFolder: localFolder))
          }
        }
      }
      try visit(root, prefix: "")
      return entries
    }
  }

  func needsDownload(_ path: String) throws -> Bool {
    try !available(url(path))
  }

  func download(_ path: String) async throws {
    try requestDownload(url(path))
    while try needsDownload(path) {
      let status = try url(path).resourceValues(forKeys: [.ubiquitousItemDownloadingErrorKey])
      if let error = status.ubiquitousItemDownloadingError { throw error }
      try await Task.sleep(for: .milliseconds(250))
    }
  }

  func stale(_ path: String) throws -> Bool {
    try cloud(url(path)).status == .downloaded
  }

  func requiresDownload(_ path: String) async throws -> Bool {
    guard let status = try cloud(url(path)).status else { return false }
    return status != .current
  }

  func waitForCurrent(_ path: String, timeout: Duration? = nil) async throws {
    guard try await requiresDownload(path) else { return }
    try requestDownload(url(path))
    let start = ContinuousClock.now
    while try cloud(url(path)).status != .current {
      if let timeout, ContinuousClock.now - start >= timeout { throw VaultError.Unavailable }
      let values = try url(path).resourceValues(forKeys: [.ubiquitousItemDownloadingErrorKey])
      if let error = values.ubiquitousItemDownloadingError { throw error }
      try await Task.sleep(for: .milliseconds(250))
    }
  }

  private func checkWritable(_ item: URL) throws {
    let metadata = try itemMetadata(item)
    if let status = metadata.status, status != .current {
      throw VaultError.Unavailable
    }
    if metadata.conflicts == true { throw VaultError.Conflict }
  }

  func read(path: String) throws -> Data {
    let item = try url(path)
    let metadata = try cloud(item)
    guard metadata.status != .notDownloaded else { throw VaultError.Unavailable }
    if metadata.status == .downloaded {
      // Coordinating a read can wait for iCloud. The stale snapshot is for display only.
      let fd = open(item.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
      guard fd >= 0 else { throw VaultError.Unavailable }
      let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      defer { try? handle.close() }
      return try handle.readToEnd() ?? Data()
    }
    return try coordinatedRead(item) { try Data(contentsOf: $0) }
  }

  func write(path: String, expected: Data, data: Data) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      writingItemAt: try url(path), options: .forReplacing,
      error: &coordination
    ) { item in
      result = Result {
        try checkWritable(item)
        guard try Data(contentsOf: item) == expected else { throw VaultError.Conflict }
        try data.write(to: item, options: .atomic)
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  func create(path: String, folder: Bool, data: Data) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(writingItemAt: try url(path), options: [], error: &coordination)
    { item in
      result = Result { try publish(item, path: path, folder: folder, data: data) }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  func matchesShare(path: String, source: URL) throws -> Bool {
    let item = try url(path)
    guard FileManager.default.fileExists(atPath: item.path) else { return false }
    return try coordinatedRead(item) { FileManager.default.contentsEqual(atPath: $0.path, andPath: source.path) }
  }

  func publishShare(path: String, from source: URL) throws {
    guard let shareDirectory else { throw VaultError.Unavailable }
    let copy = shareDirectory.appending(component: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: copy) }
    try FileManager.default.copyItem(at: source, to: copy)
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(writingItemAt: try url(path), options: [], error: &coordination) { item in
      result = Result {
        let target = try destination(item, path: path)
        try publishExclusive(copy.path, to: target)
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  private func publishExclusive(_ staged: String, to target: String) throws {
    if renamex_np(staged, target, UInt32(RENAME_EXCL)) == 0 { return }
    guard errno == EXDEV, shareDirectory != nil else {
      throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
    }
    // A rename cannot cross volumes. Only publish the fully synced sibling.
    let parent = (target as NSString).deletingLastPathComponent
    let sibling = parent + "/.datalith-" + UUID().uuidString
    let source = open(staged, O_RDONLY | O_NOFOLLOW)
    guard source >= 0 else { throw VaultError.Unavailable }
    defer { close(source) }
    let copy = open(sibling, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_EXLOCK | O_NONBLOCK, 0o600)
    guard copy >= 0 else { throw VaultError.Unavailable }
    defer { close(copy) }
    guard fcopyfile(source, copy, nil, copyfile_flags_t(COPYFILE_DATA)) == 0, fsync(copy) == 0,
      renamex_np(sibling, target, UInt32(RENAME_EXCL)) == 0
    else {
      let failure = errno
      unlink(sibling)
      throw failure == EEXIST ? VaultError.Conflict : VaultError.Unavailable
    }
    unlink(staged)
  }

  // URL.path can decompose accents. Keep the requested bytes for new directory entries.
  private func destination(_ item: URL, path: String) throws -> String {
    guard let leaf = path.split(separator: "/").last, item.lastPathComponent == leaf else {
      throw VaultError.Conflict
    }
    return item.deletingLastPathComponent().path + "/" + leaf
  }

  private func publish(_ item: URL, path: String, folder: Bool, data: Data) throws {
    let target = try destination(item, path: path)
    if folder {
      guard mkdir(target, 0o755) == 0 else {
        throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
      }
    } else {
      // Publish only complete bytes. A killed writer can leave a hidden staging file,
      // but never a partial document occupying the name required by Undo.
      let parent = shareDirectory ?? item.deletingLastPathComponent()
      if shareDirectory != nil {
        try FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
      }
      let reservation = try Stage(reserving: path, parent: parent)
      let staged = parent.appending(component: reservation.name).path
      if let stageRecord {
        try JSONEncoder().encode(reservation).write(to: stageRecord, options: .atomic)
      }
      let descriptor = open(staged, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_EXLOCK | O_NONBLOCK, 0o600)
      guard descriptor >= 0 else {
        if let stageRecord { try? FileManager.default.removeItem(at: stageRecord) }
        throw VaultError.Unavailable
      }
      let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
      var published = false
      defer { try? handle.close() }
      defer {
        if published || unlink(staged) == 0, let stageRecord {
          try? FileManager.default.removeItem(at: stageRecord)
        }
      }
      if let stageRecord {
        let stage = try Stage(
          path: path, name: (staged as NSString).lastPathComponent,
          descriptor: descriptor, bytes: data)
        try JSONEncoder().encode(stage).write(to: stageRecord, options: .atomic)
      }
      try handle.write(contentsOf: data)
      try handle.synchronize()
      try publishExclusive(staged, to: target)
      published = true
    }
  }

  let titleRename = OSAllocatedUnfairLock<(String, String)?>(initialState: nil)

  func rename(from: String, to: String) throws {
    // Refuse the numbered sibling the catalog normally chooses on collision.
    // Case-only changes go through a temporary name managed by the catalog.
    if let (original, target) = titleRename.withLock({ $0 }), from == original, to != target,
      original.caseInsensitiveCompare(target) != .orderedSame
    {
      throw VaultError.Conflict
    }
    let coordinator = NSFileCoordinator()
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    coordinator.coordinate(
      writingItemAt: try url(from), options: .forMoving,
      writingItemAt: try url(to), options: [], error: &coordination
    ) { source, destination in
      result = Result {
        try checkWritable(source)
        let target = try self.destination(destination, path: to)
        coordinator.item(at: source, willMoveTo: destination)
        guard renamex_np(source.path, target, UInt32(RENAME_EXCL)) == 0 else {
          throw errno == EEXIST ? VaultError.Conflict : VaultError.Unavailable
        }
        coordinator.item(at: source, didMoveTo: destination)
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }

  func delete(path: String, expected: Data?) throws {
    var coordination: NSError?
    var result: Result<Void, Error> = .failure(VaultError.Unavailable)
    NSFileCoordinator().coordinate(
      writingItemAt: try url(path), options: .forDeleting,
      error: &coordination
    ) { item in
      result = Result {
        if let expected {
          try checkWritable(item)
          guard try Data(contentsOf: item) == expected else { throw VaultError.Conflict }
          guard unlink(item.path) == 0 else { throw VaultError.Unavailable }
        } else if rmdir(item.path) != 0 {
          throw VaultError.Conflict
        }
      }
    }
    if let coordination { throw coordination }
    try result.get()
  }
}
