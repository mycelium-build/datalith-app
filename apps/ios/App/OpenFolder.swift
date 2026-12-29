import Foundation
import Observation

struct OpenFolder: Sendable {
  static let documentationRoot = FolderProvider.documentationRoot
  static let documentationID = documentationRoot.standardizedFileURL.path
  let root: URL
  let provider: FolderProvider
  let vault: MobileVault
  let catalog: MobileCatalog
  let readOnly: Bool
  private(set) var revision = UUID()
  private(set) var children: [String: [Entry]] = [:]
  private(set) var files: [String: Entry] = [:]

  init(root: URL, provider: FolderProvider, readOnly: Bool = false) throws {
    self.root = root
    self.provider = provider
    self.readOnly = readOnly
    vault = MobileVault(provider: provider, readOnly: readOnly)
    catalog = try provider.embedded ?? vault.openCatalog(identity: root.standardizedFileURL.path)
    try refresh()
  }

  static func documentation() throws -> Self {
    let provider = FolderProvider(documentation: try documentationCatalog())
    return try Self(root: documentationRoot, provider: provider, readOnly: true)
  }

  mutating func refresh() throws {
    let entries = try vault.entries().filter { $0.folder || $0.readable || $0.icon == "image" }
    revision = UUID()
    children = Dictionary(grouping: entries, by: \.parent)
    files = Dictionary(entries.filter { !$0.folder }.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
  }
}

@MainActor @Observable
final class FolderIndex {
  private(set) var current: OpenFolder
  private var refreshing: Task<Void, Never>?

  init(_ folder: OpenFolder) { current = folder }

  func replace(_ folder: OpenFolder) {
    refreshing?.cancel()
    current = folder
  }

  func observe(_ navigation: ReaderNavigation, busy: () -> Bool = { false }, draft: () -> NoteDraft?) async {
    guard !current.readOnly else { return }
    let watcher = FolderWatcher(root: current.root)
    NSFileCoordinator.addFilePresenter(watcher)
    defer { NSFileCoordinator.removeFilePresenter(watcher) }
    for await _ in watcher.changes.stream {
      repeat {
        do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
      } while busy() || current.catalog.state() == .loading
      refresh(navigation, excluding: draft(), watching: true)
    }
  }

  func refresh(_ navigation: ReaderNavigation, excluding draft: NoteDraft?,
    retryDownloads: Bool = false, watching: Bool = false) {
    refreshing?.cancel()
    var opened = navigation.tabs.opened
    if let draft { opened.remove(draft.entry.path) }
    // The iCloud file presenter checks for conflicts before updating the selected document.
    if watching, current.provider.inICloud, let entry = navigation.document?.entry { opened.remove(entry.path) }
    refreshing = Task { [current, opened] in
      let result = await Task.detached {
        var next = FileChange.Result(folder: current)
        if retryDownloads { try? await current.provider.download { _, _ in } }
        try? current.catalog.refresh()
        try? next.reload(opened)
        return next
      }.value
      guard !Task.isCancelled else { return }
      self.current = result.folder
      for document in result.documents.values { navigation.update(document) }
      draft?.checkForChanges()
    }
  }
}

private final class FolderWatcher: NSObject, NSFilePresenter {
  let presentedItemURL: URL?
  let presentedItemOperationQueue = OperationQueue()
  let changes = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))

  init(root: URL) {
    presentedItemURL = root
    presentedItemOperationQueue.maxConcurrentOperationCount = 1
  }

  func presentedItemDidChange() { changes.continuation.yield() }
  func presentedSubitemDidAppear(at url: URL) { changes.continuation.yield() }
  func presentedSubitemDidChange(at url: URL) { changes.continuation.yield() }
  func presentedSubitem(at oldURL: URL, didMoveTo newURL: URL) { changes.continuation.yield() }
  func accommodatePresentedSubitemDeletion(at url: URL, completionHandler: @escaping @Sendable (Error?) -> Void) {
    completionHandler(nil)
    changes.continuation.yield()
  }
}
