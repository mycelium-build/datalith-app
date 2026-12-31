import Foundation
import Synchronization
import Testing

@testable import DatalithDuo

@MainActor @Test func aPlaceholderOpensOnlyAfterItsRealContentsArrive() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let path = "Forest.md"
  let file = root.appending(path: path)
  try Data().write(to: file)
  let missing = Mutex(true)
  let opening = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
  let checking = Mutex(false)
  let provider = try FolderProvider(root: root) { _, _ in
    if checking.withLock({ $0 }) { opening.continuation.yield() }
    return missing.withLock { $0 }
  }
  let folder = try await OpenFolder(root: root, provider: provider, streamDownloads: true)
  let entry = try #require(folder.files[path])
  let downloads = try #require(folder.downloads)
  defer { downloads.cancel() }
  try await folder.prepareSearch(retry: false)
  #expect(folder.searchIncomplete)
  checking.withLock { $0 = true }
  let navigation = ReaderNavigation()
  let action = NoteTabs.Action.open(entry)
  navigation.navigate(action)
  let loading = navigation.tabs.showingDownload(navigation.requested).current.document
  #expect(loading?.entry == entry && loading?.downloading == true)
  #expect(loading?.source == nil)
  let request = Task {
    await navigation.load(action, PanelLayout(insets: .init(), size: .zero), folder: folder)
  }
  defer { request.cancel() }
  for await _ in opening.stream { break }
  #expect(navigation.requested == action)
  #expect(navigation.document == nil)
  #expect(throws: VaultError.Unavailable) {
    try folder.vault.save(path: path, expected: "", data: "Overwrite")
  }
  #expect(try Data(contentsOf: file).isEmpty)
  let text = "Birch and spruce"
  try Data(text.utf8).write(to: file, options: .atomic)
  missing.withLock { $0 = false }
  await request.value
  #expect(navigation.document?.fileText == text)
  #expect(downloads.done == 1)
  #expect(!navigation.failed)
}

@MainActor @Test func selectingANoteBypassesTheQueueAndCancellationStopsTheRest() async throws {
  let paths = (0..<12).map { "\($0).md" }
  let started = Mutex<[String]>([])
  let opening = AsyncStream<Void>.makeStream()
  let batch = DownloadBatch(request: { path, _ in
    started.withLock { $0.append(path) }
    if path == paths[10] { opening.continuation.yield() }
    if path != paths.last { try await Task.sleep(for: .seconds(30)) }
    return URL.temporaryDirectory.appending(path: path)
  }, available: { _ in true })
  let queue = CloudDownloads(paths: paths, total: paths.count, batch: batch)
  queue.start()
  defer { queue.cancel() }
  try await queue.prioritize(paths[11])
  try await queue.prioritize(paths[11])
  #expect(queue.done == 1)
  #expect(started.withLock { $0.filter { $0 == paths[11] }.count } == 1)
  let waiting = Task { try await queue.prioritize(paths[10]) }
  for await _ in opening.stream { break }
  queue.cancel()
  await #expect(throws: CancellationError.self) { try await waiting.value }
  #expect(!queue.running)
  #expect(queue.done == 1)
  #expect(!started.withLock { $0.contains(paths[8]) })
}

@MainActor @Test func failedDownloadCanBeRetried() async throws {
  let attempts = Mutex(0)
  let batch = DownloadBatch(request: { path, _ in
    let attempt = attempts.withLock { $0 += 1; return $0 }
    if attempt == 1 { throw VaultError.Unavailable }
    return URL.temporaryDirectory.appending(path: path)
  }, available: { _ in true })
  let queue = CloudDownloads(paths: ["Rock.md"], total: 3, batch: batch)
  await #expect(throws: VaultError.Unavailable) { try await queue.prioritize("Rock.md") }
  #expect(queue.done == 2)
  #expect(!queue.running)
  queue.start()
  try await queue.prioritize("Rock.md")
  #expect(queue.done == 3)
  #expect(!queue.incomplete)
}

@Test func localVaultSkipsCloudRequestsForFiveThousandFiles() throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let contents = Data("Expedition".utf8)
  for index in 0..<5000 { try contents.write(to: root.appending(path: "\(index).md")) }
  let lookups = Mutex(0)
  let provider = try FolderProvider(root: root) { url, values in
    try FolderProvider.needsDownload(url, values) { file in
      lookups.withLock { $0 += 1 }
      return try FolderProvider.downloadStatus(file)
    }
  }
  let vault = MobileVault(provider: provider, readOnly: false)
  #expect(try vault.entries().count == 5000)
  #expect(lookups.withLock { $0 } == 0)
}

@MainActor @Test func aFileThatNeverArrivesDoesNotBlockTheTreeOrOtherNotes() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data().write(to: root.appending(path: "Offline.md"))
  try Data("Pine".utf8).write(to: root.appending(path: "Ready.md"))
  let provider = try FolderProvider(root: root) { file, _ in file.lastPathComponent == "Offline.md" }
  let folder = try await OpenFolder(root: root, provider: provider, streamDownloads: true)
  let downloads = try #require(folder.downloads)
  downloads.start()
  defer { downloads.cancel() }
  try await folder.prepareSearch()
  #expect(folder.searchIncomplete)
  #expect(folder.files["Offline.md"] != nil)
  let ready = try #require(folder.files["Ready.md"])
  let navigation = ReaderNavigation()
  await navigation.load(.open(ready), PanelLayout(insets: .init(), size: .zero), folder: folder)
  #expect(navigation.document?.fileText == "Pine")
  #expect(downloads.running && downloads.done == 1 && downloads.total == 2)
}

@MainActor @Test func submittedFilesDoNotHoldUpTheRestOfTheBatch() async throws {
  let paths = (0..<32).map { "\($0).md" }
  let submitted = Mutex<Set<String>>([])
  let ready = Mutex(false)
  let batch = DownloadBatch(request: { path, foreground in
    if !foreground { _ = submitted.withLock { $0.insert(path) } }
    return URL.temporaryDirectory.appending(path: path)
  }, available: { _ in ready.withLock { $0 } })
  let queue = CloudDownloads(paths: paths, total: paths.count, batch: batch)
  queue.start()
  defer { queue.cancel() }
  for _ in 0..<100 where submitted.withLock({ $0.count }) != paths.count {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(submitted.withLock { $0 } == Set(paths))
  #expect(queue.done == 0 && queue.running)
  ready.withLock { $0 = true }
  for _ in 0..<100 where queue.running { try await Task.sleep(for: .milliseconds(20)) }
  #expect(queue.done == paths.count && queue.indexing)
  queue.indexed()
  #expect(!queue.busy)
}

@Test func reopeningKeepsUnchangedRowsUntilTheProviderFinishesListing() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let sub = root.appending(path: "Later")
  try FileManager.default.createDirectory(at: sub, withIntermediateDirectories: true)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("first".utf8).write(to: root.appending(path: "First.md"))
  try Data("last".utf8).write(to: sub.appending(path: "Last.md"))
  do {
    let initial = try await OpenFolder(root: root, provider: FolderProvider(root: root))
    try await initial.prepareSearch()
  }
  try FileManager.default.moveItem(at: sub.appending(path: "Last.md"), to: sub.appending(path: "Next.md"))
  let blocked = Mutex(false)
  let gate = DispatchSemaphore(value: 0)
  let provider = try FolderProvider(root: root) { file, _ in
    if file.lastPathComponent == "Next.md" {
      blocked.withLock { $0 = true }
      _ = gate.wait(timeout: .now() + 5)
    }
    return false
  }
  defer { gate.signal() }
  var folder = try await OpenFolder(root: root, provider: provider, priority: ["First.md"])
  for _ in 0..<100 where !blocked.withLock({ $0 }) { try await Task.sleep(for: .milliseconds(20)) }
  try #require(blocked.withLock { $0 })
  await folder.seed()
  try #require(folder.files["Later/Last.md"] != nil)
  let version = folder.revision
  await folder.seed()
  try await folder.nextListing()
  #expect(folder.revision == version)
  gate.signal()
  while !folder.listingFinished { try await folder.nextListing() }
  #expect(folder.files["Later/Last.md"] == nil)
  #expect(folder.files["Later/Next.md"] != nil)
}

@MainActor @Test(arguments: [true, false])
func externalChangesSurviveAnActionDuringListing(create: Bool) async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let sub = root.appending(path: "Later")
  try FileManager.default.createDirectory(at: sub, withIntermediateDirectories: true)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("first".utf8).write(to: root.appending(path: "First.md"))
  try Data("last".utf8).write(to: sub.appending(path: "Last.md"))
  let gate = DispatchSemaphore(value: 0)
  let blocked = Mutex(true)
  let provider = try FolderProvider(root: root) { file, _ in
    if file.lastPathComponent == "Last.md", blocked.withLock({ $0 }) {
      _ = gate.wait(timeout: .now() + 5)
    }
    return false
  }
  defer { gate.signal() }
  var opening = try await OpenFolder(root: root, provider: provider, streamDownloads: true, priority: [])
  for _ in 0..<40 where opening.files["First.md"] == nil { try await opening.nextListing() }
  try #require(!opening.listingFinished && opening.files["First.md"] != nil)
  let index = FolderIndex(opening)
  let navigation = ReaderNavigation()
  let folder = opening
  let change = Task.detached { try create ? FileChange.create("", .newNote, "Garden").execute(in: folder, opened: []) : nil }
  blocked.withLock { $0 = false }
  gate.signal()
  if let result = try await change.value {
    index.replace(result.folder)
    #expect(index.current.files["Garden.md"] != nil)
  } else {
    try await folder.prepareSearch()
    index.refresh(navigation, excluding: nil)
  }
  for _ in 0..<100 where !index.current.listingFinished || folder.catalog.state() == .loading {
    try await Task.sleep(for: .milliseconds(20))
  }
  try #require(index.current.listingFinished)
  #expect(index.current.downloads == nil)
  let observer = Task { await index.observe(navigation) { nil } }
  defer { observer.cancel() }
  try await Task.sleep(for: .milliseconds(100))
  let outside = try FolderProvider(root: root)
  try await Task.detached {
    try outside.create(path: "Outside.md", folder: false, data: Data("orchardmarker".utf8))
  }.value
  for _ in 0..<150 where index.current.files["Outside.md"] == nil {
    try await Task.sleep(for: .milliseconds(20))
  }
  #expect(index.current.files["Outside.md"] != nil)
  #expect(try folder.catalog.search(query: "orchardmarker").count == 1)
}

@MainActor @Test func replacingTheFolderKeepsTheRefreshForAnArrivingFile() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("cloudword".utf8).write(to: root.appending(path: "Cloud.md"))
  let missing = Mutex(true)
  let provider = try FolderProvider(root: root) { file, _ in
    file.lastPathComponent == "Cloud.md" && missing.withLock { $0 }
  }
  let folder = try await OpenFolder(root: root, provider: provider, streamDownloads: true)
  let downloads = try #require(folder.downloads)
  try await folder.prepareSearch(retry: false)
  let index = FolderIndex(folder)
  let navigation = ReaderNavigation()
  let created = try await Task.detached {
    try FileChange.create("", .newNote, "Garden").execute(in: folder, opened: [])
  }.value

  // Hold a scan that has already seen the placeholder until both UI events have fired.
  let listed = AsyncStream<Void>.makeStream()
  let resume = DispatchSemaphore(value: 0)
  defer { resume.signal() }
  provider.listing.withLock { callback in
    callback = { _ in
      listed.continuation.yield()
      _ = resume.wait(timeout: .now() + 5)
    }
  }
  let scan = Task.detached { try folder.catalog.refresh() }
  for await _ in listed.stream { break }
  missing.withLock { $0 = false }
  try await downloads.prioritize("Cloud.md")
  try #require(downloads.indexing && folder.catalog.state() == .loading)
  index.refresh(navigation, excluding: nil, watching: true)
  index.replace(created.folder)
  resume.signal()
  try await scan.value
  for _ in 0..<150 where downloads.busy { try await Task.sleep(for: .milliseconds(20)) }
  #expect(!downloads.busy)
  #expect(index.current.files["Garden.md"] != nil)
  #expect(try folder.catalog.search(query: "cloudword").map(\.item.path) == ["Cloud.md"])
}

@MainActor @Test func filesArrivingInAnOpenVaultJoinTheDownloads() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  func write(_ name: String, _ text: String) throws {
    try Data(text.utf8).write(to: root.appending(path: name), options: .atomic)
  }
  try write("Ready.md", "Pine")
  let missing = Mutex<Set<String>>([])
  let provider = try FolderProvider(root: root) { file, _ in missing.withLock { $0.contains(file.lastPathComponent) } }
  let index = FolderIndex(try await OpenFolder(root: root, provider: provider, streamDownloads: true))
  let navigation = ReaderNavigation()
  defer { index.current.downloads?.cancel() }
  try #require(index.current.downloads == nil)

  func list(_ name: String, _ text: String) async throws -> Entry {
    _ = missing.withLock { $0.insert(name) }
    try write(name, text)
    let revision = index.current.revision
    index.refresh(navigation, excluding: nil, watching: true)
    for _ in 0..<150 where index.current.revision == revision { try await Task.sleep(for: .milliseconds(20)) }
    return try #require(index.current.files[name])
  }
  func open(_ entry: Entry, _ text: String) async throws {
    let request = Task {
      await navigation.load(.open(entry), PanelLayout(insets: .init(), size: .zero), folder: index.current)
    }
    try await Task.sleep(for: .milliseconds(100))
    try write(entry.path, text)
    _ = missing.withLock { $0.remove(entry.path) }
    await request.value
    #expect(navigation.document?.fileText == text)
    #expect(!navigation.failed)
  }

  try await open(list("Tides.md", ""), "Low water at noon")

  // An image is only shown inside a note, so nobody asks for it by name.
  for _ in 0..<150 where index.current.downloads?.running == true { try await Task.sleep(for: .milliseconds(20)) }
  _ = try await list("Shore.png", "")
  let images = try #require(index.current.downloads)
  #expect(images.running && images.listedAsMissing("Shore.png"))
  missing.withLock { $0 = [] }
  for _ in 0..<150 where images.running { try await Task.sleep(for: .milliseconds(20)) }
  #expect(!images.incomplete)

  // Another device replaces a note that was already here, before the vault is listed again.
  _ = missing.withLock { $0.insert("Ready.md") }
  try await open(#require(index.current.files["Ready.md"]), "Pine and larch")
}

@MainActor @Test func anOpenNoteShowsTheImageThatArrivesAfterIt() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  try Data("![[Shore.png]]".utf8).write(to: root.appending(path: "Shore.md"))
  var folder = try await OpenFolder(root: root, provider: FolderProvider(root: root), streamDownloads: true)
  let navigation = ReaderNavigation()
  await navigation.load(.open(try #require(folder.files["Shore.md"])), PanelLayout(insets: .init(), size: .zero), folder: folder)
  #expect(navigation.document?.source?.missingImages == 1)
  let opened = navigation.document?.id
  await navigation.resolveImages(in: folder)
  #expect(navigation.document?.id == opened)

  try Data().write(to: root.appending(path: "Shore.png"))
  try await folder.prepareSearch(retry: false)
  try folder.refresh(folder.catalog.refreshTree())
  await navigation.resolveImages(in: folder)
  let image = navigation.document?.source?.paragraphs.first?.runs.first?.media
  #expect(image == .local(path: "Shore.png"))
}
