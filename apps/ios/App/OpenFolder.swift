import Foundation
import Observation
import Synchronization

private final class FolderListing: Sendable {
  private struct State {
    var rows: [Entry] = []
    var cancelled = false
    var finished = false
    var downloads: CloudDownloads?
  }
  private let state = Mutex(State())

  /// The visible rows of one folder.
  static func rows(_ items: [DocumentInfo]) -> [Entry] {
    let visible = items.filter { !$0.path.split(separator: "/").contains(where: { $0.hasPrefix(".") }) && !$0.path.contains("\\") }
    guard let first = visible.first else { return [] }
    let parent = (first.path as NSString).deletingLastPathComponent
    return fileTree(files: visible.filter { !$0.folder }.map(\.path), folders: visible.filter(\.folder).map(\.path))
      .filter { $0.parent == parent }
  }

  func append(_ items: [DocumentInfo]) throws {
    let entries = Self.rows(items)
    try state.withLock {
      if $0.cancelled { throw CancellationError() }
      $0.rows += entries
    }
  }

  func drain() -> [Entry] {
    state.withLock { value in defer { value.rows = [] }; return value.rows }
  }

  func finish(_ queue: () -> CloudDownloads?) -> CloudDownloads? {
    state.withLock {
      if !$0.finished {
        $0.rows = []
        $0.downloads = queue()
        $0.finished = true
      }
      return $0.downloads
    }
  }

  func waitForDownloads(_ catalog: MobileCatalog) async throws -> CloudDownloads? {
    while !state.withLock({ $0.finished }) {
      if state.withLock({ $0.cancelled }) || catalog.state() == .error { throw VaultError.Unavailable }
      try await Task.sleep(for: .milliseconds(50))
    }
    return state.withLock { $0.downloads }
  }

  func cancel() { state.withLock { $0.cancelled = true } }
}

struct OpenFolder: Sendable {
  static let documentationRoot = FolderProvider.documentationRoot
  static let documentationID = documentationRoot.standardizedFileURL.path
  let root: URL
  let provider: FolderProvider
  let vault: MobileVault
  let catalog: MobileCatalog
  private(set) var downloads: CloudDownloads?
  private var queued: Set<DocumentInfo> = []
  private var listing: FolderListing?
  var listingFinished: Bool { listing == nil }
  private let streamDownloads: Bool
  let readOnly: Bool
  private(set) var revision = UUID()
  private(set) var children: [String: [Entry]] = [:]
  private(set) var files: [String: Entry] = [:]

  init(root: URL, provider: FolderProvider, readOnly: Bool = false, streamDownloads: Bool = false,
    priority: [String]? = nil) async throws {
    self.root = root
    self.provider = provider
    self.readOnly = readOnly
    self.streamDownloads = streamDownloads
    vault = MobileVault(provider: provider, readOnly: readOnly)
    if let embedded = provider.embedded {
      catalog = embedded
      try refresh()
      return
    }
    guard try root.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true else { throw VaultError.Unavailable }
    let updates = FolderListing()
    listing = updates
    provider.listing.withLock { $0 = { try updates.append($0) } }
    catalog = try vault.openPrioritized(identity: root.standardizedFileURL.path, paths: priority ?? [])
    if priority == nil {
      while !listingFinished { try await nextListing() }
    }
  }

  func prioritize(_ path: String) async throws {
    if let listing, streamDownloads {
      if await provider.available(path) { return }
      try await listing.waitForDownloads(catalog)?.prioritize(path)
    } else {
      try await downloads?.prioritize(path)
    }
    // Another device can replace a file after it was listed, when the queue no longer covers it.
    if streamDownloads, await !provider.available(path) { try await provider.downloads.open(path) }
  }

  func cancel() {
    listing?.cancel()
    if !readOnly { catalog.cancelScan() }
  }

  private mutating func add(_ entries: [Entry]) {
    guard !entries.isEmpty else { return }
    let visible = entries.filter { $0.folder || $0.readable || $0.icon == "image" }
    for (parent, rows) in Dictionary(grouping: visible, by: \.parent) where children[parent] != rows {
      children[parent] = rows
      for entry in rows where !entry.folder { files[entry.path] = entry }
      revision = UUID()
    }
  }

  @concurrent mutating func nextListing() async throws {
    guard let listing else { return }
    if let tree = catalog.scanTree() {
      try refresh(tree)
      return
    }
    if catalog.state() == .error && !catalog.cacheBusy() { throw VaultError.Unavailable }
    let rows = listing.drain()
    if rows.isEmpty { try await Task.sleep(for: .milliseconds(30)) }
    else { add(rows) }
  }

  @concurrent mutating func seed() async {
    guard !listingFinished, children.isEmpty else { return }
    add(catalog.cachedTree())
  }

  private static func queue(_ entries: [Entry], _ provider: FolderProvider, _ catalog: MobileCatalog) -> CloudDownloads? {
    let missing = Set(provider.unavailableFiles)
    guard !missing.isEmpty else { return nil }
    let files = entries.filter { !$0.folder }.map(\.path)
    let paths = files.filter(missing.contains)
    guard !paths.isEmpty else { return nil }
    return CloudDownloads(paths: paths, total: files.count, batch: provider.downloads, catalog: catalog)
  }

  static func documentation() async throws -> Self {
    let provider = FolderProvider(documentation: try documentationCatalog())
    return try await Self(root: documentationRoot, provider: provider, readOnly: true)
  }

  mutating func refresh(_ tree: [Entry]? = nil) throws {
    let entries = try (tree ?? vault.entries()).filter { $0.folder || $0.readable || $0.icon == "image" }
    if let listing, streamDownloads {
      downloads = listing.finish { Self.queue(entries, provider, catalog) }
      queued = Set(provider.unavailable.withLock { $0 })
    }
    listing = nil
    revision = UUID()
    children = Dictionary(grouping: entries, by: \.parent)
    files = Dictionary(entries.filter { !$0.folder }.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
  }

  /// Reads only the folders that hold these paths, and the folders that are new there.
  /// The folder watcher still reads the whole vault after the change.
  mutating func refresh(around paths: [String]) throws {
    var pending = Set(paths.map { ($0 as NSString).deletingLastPathComponent })
    let known = Set(children.values.joined().lazy.filter(\.folder).map(\.path)).union([""])
    guard listingFinished, pending.isSubset(of: known) else { return try refresh() }
    var tree = children
    while let parent = pending.popFirst() {
      let rows = FolderListing.rows(try provider.listChildren(parent: parent))
        .filter { $0.folder || $0.readable || $0.icon == "image" }
      let folders = Set(rows.filter(\.folder).map(\.path))
      let before = Set((children[parent] ?? []).filter(\.folder).map(\.path))
      for gone in before.subtracting(folders) {
        tree = tree.filter { $0.key != gone && !$0.key.hasPrefix(gone + "/") }
      }
      tree[parent] = rows.isEmpty ? nil : rows
      pending.formUnion(folders.subtracting(before))
    }
    try refresh(tree.values.flatMap(\.self))
  }

  /// Files that arrive after the first listing get a queue once the previous one has stopped.
  /// A version is queued only once, so a file the system evicts is not downloaded in a loop.
  @MainActor mutating func queueArrivals(after previous: Self) {
    downloads = previous.downloads
    queued = previous.queued
    guard streamDownloads, downloads?.running != true else { return }
    let missing = Set(provider.unavailable.withLock { $0 })
    guard !missing.isSubset(of: queued),
      let next = Self.queue(Array(files.values), provider, catalog) else { return }
    if let downloads, downloads.paused, downloads.incomplete { next.cancel() } else { next.start() }
    downloads = next
    queued.formUnion(missing)
  }
}

extension MobileCatalog {
  func refreshTree() throws -> [Entry]? {
    try refresh()
    return scanTree()
  }
}

@MainActor @Observable
final class FolderIndex {
  private(set) var current: OpenFolder
  private var pendingRefresh: (navigation: ReaderNavigation, draft: NoteDraft?, watching: Bool)?
  private var refreshing: Task<Void, Never>?
  private var following: Task<Void, Never>?

  init(_ folder: OpenFolder) { current = folder }

  func replace(_ folder: OpenFolder) {
    var folder = folder
    if current.listingFinished { folder.queueArrivals(after: current) }
    else if folder.listingFinished { folder.downloads?.start() }
    current = folder
  }

  func follow(_ path: String, navigation: ReaderNavigation, newTab: Bool,
    relativeTo source: String? = nil, heading: String? = nil) {
    following?.cancel()
    let request = navigation.navigationID
    following = Task { [weak self] in
      while let self, !Task.isCancelled, request == navigation.navigationID, navigation.requested == nil {
        if let source, current.listingFinished {
          await openLink(path, source: source, navigation: navigation, request: request)
          return
        }
        if source == nil, let entry = current.files[path] {
          navigation.navigate(heading.map { .heading(entry, $0) } ?? (newTab ? .newTab(entry) : .open(entry)))
          return
        }
        if current.listingFinished || (current.catalog.state() == .error && !current.catalog.cacheBusy()) {
          navigation.fileMissing()
          return
        }
        try? await Task.sleep(for: .milliseconds(50))
      }
    }
  }

  private func openLink(_ path: String, source: String, navigation: ReaderNavigation, request: UUID) async {
    let files = current.files
    let resolved = await Task.detached {
      linkPath(files: Array(files.keys), current: source, target: path)
    }.value
    guard !Task.isCancelled, request == navigation.navigationID else { return }
    guard let resolved, let entry = current.files[resolved] else { navigation.fileMissing(); return }
    let fragment = Destination.local(path: resolved).url(target: path)?.fragment(percentEncoded: false)
    navigation.navigate(fragment.map { .heading(entry, $0) } ?? .open(entry))
  }

  func restore(_ entry: Entry, navigation: ReaderNavigation, missing: () -> Void) async {
    let folder = current
    if folder.listingFinished {
      if folder.files[entry.path] == nil && !folder.provider.incompleteListing { missing(); return }
      await navigation.loadRestored(entry, in: folder)
      return
    }
    let document = await Task.detached(priority: .userInitiated) { try? OpenDocument(entry: entry, folder: folder) }.value
    if let document, !Task.isCancelled, navigation.document?.entry == entry, navigation.document?.downloading == true {
      navigation.update(document)
    }
  }

  private func populate(_ navigation: ReaderNavigation) async {
    var next = current
    await next.seed()
    while !Task.isCancelled, !current.listingFinished {
      do {
        if next.revision != current.revision {
          replace(next)
          if next.listingFinished { return }
          try await Task.sleep(for: .milliseconds(100))
        }
        try await next.nextListing()
      } catch {
        if !Task.isCancelled { navigation.fileMissing() }
        return
      }
    }
  }

  func observe(_ navigation: ReaderNavigation, busy: () -> Bool = { false }, draft: () -> NoteDraft?) async {
    guard !current.readOnly else { return }
    let watcher = FolderWatcher(root: current.root)
    NSFileCoordinator.addFilePresenter(watcher)
    defer { NSFileCoordinator.removeFilePresenter(watcher) }
    await populate(navigation)
    for await _ in watcher.changes.stream {
      // The final refresh already covers changes made during the transfer.
      if current.downloads?.running == true { continue }
      repeat {
        do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
      } while busy()
      guard await current.changed(watcher.reported()) else { continue }
      refresh(navigation, excluding: draft(), watching: true)
      await refreshing?.value
    }
  }

  func refresh(_ navigation: ReaderNavigation, excluding draft: NoteDraft?,
    retryDownloads: Bool = false, watching: Bool = false) {
    if retryDownloads, let downloads = current.downloads, downloads.incomplete {
      downloads.start()
      return
    }
    pendingRefresh = (navigation, draft, watching)
    if refreshing == nil { refreshing = Task { await drainRefreshes() } }
  }

  private func drainRefreshes() async {
    defer {
      refreshing = nil
      current.downloads?.indexed()
    }
    while let request = pendingRefresh {
      if current.catalog.state() == .loading {
        try? await Task.sleep(for: .milliseconds(100))
        continue
      }
      pendingRefresh = nil
      let folder = current
      let (navigation, draft, watching) = request
      var opened = navigation.tabs.opened
      if let draft { opened.remove(draft.entry.path) }
      // The iCloud file presenter checks for conflicts before updating the selected document.
      if watching, folder.provider.inICloud, let entry = navigation.document?.entry { opened.remove(entry.path) }
      do {
        let result = try await Self.reload(folder, opened: opened)
        // A file action may have installed a newer tree while the provider was reading.
        guard current.revision == folder.revision else {
          pendingRefresh = pendingRefresh ?? request
          continue
        }
        replace(result.folder)
        for document in result.documents.values { navigation.update(document) }
        if draft == nil { await navigation.resolveImages(in: result.folder) }
      } catch VaultError.Indexing {
        pendingRefresh = pendingRefresh ?? request
        continue
      } catch {
        // Keep the last readable tree until the next provider notification or retry.
      }
      draft?.checkForChanges()
    }
  }

  @concurrent private static func reload(_ folder: OpenFolder, opened: Set<String>) async throws -> FileChange.Result {
    var next = FileChange.Result(folder: folder)
    guard let tree = try folder.catalog.refreshTree() else { throw VaultError.Unavailable }
    try next.reload(opened, tree: tree)
    return next
  }
}

private final class FolderWatcher: NSObject, NSFilePresenter {
  let presentedItemURL: URL?
  let presentedItemOperationQueue = OperationQueue()
  let changes = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
  private let files = Mutex<Set<URL>?>([])

  init(root: URL) {
    presentedItemURL = root
    presentedItemOperationQueue.maxConcurrentOperationCount = 1
  }

  /// The files reported as changed since the last call, or nil after any other event.
  func reported() -> Set<URL>? {
    files.withLock { value in defer { value = [] }; return value }
  }

  private func report(_ file: URL? = nil) {
    files.withLock { if let file { $0?.insert(file) } else { $0 = nil } }
    changes.continuation.yield()
  }

  func presentedItemDidChange() { report() }
  func presentedSubitemDidAppear(at url: URL) { report() }
  func presentedSubitemDidChange(at url: URL) { report(url) }
  func presentedSubitem(at oldURL: URL, didMoveTo newURL: URL) { report() }
  func accommodatePresentedSubitemDeletion(at url: URL, completionHandler: @escaping @Sendable (Error?) -> Void) {
    completionHandler(nil)
    report()
  }
}

extension OpenFolder {
  /// iPadOS marks each file copied to the device, one by one, without changing its contents.
  /// Reading the whole vault for each mark kept it busy for minutes. Any doubt counts as a change.
  @concurrent func changed(_ files: Set<URL>?) async -> Bool {
    guard let files else { return true }
    // Events and the picked folder can disagree on the /private prefix.
    let roots = [root.path, root.resolvingSymlinksInPath().path].map { $0 + "/" }
    return !files.allSatisfy { file in
      guard let root = roots.first(where: file.path.hasPrefix),
        let values = try? file.resourceValues(forKeys: FolderProvider.listedKeys),
        values.isDirectory == false, values.isSymbolicLink == false else { return false }
      let path = String(file.path.dropFirst(root.count))
      return catalog.isUnchanged(document: provider.fileInfo(file, path: path, values))
    }
  }
}
