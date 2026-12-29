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
  let queue = CloudDownloads(paths: paths, total: paths.count) { path in
    started.withLock { $0.append(path) }
    if path == paths[10] { opening.continuation.yield() }
    if path != paths.last { try await Task.sleep(for: .seconds(30)) }
  }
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
  let queue = CloudDownloads(paths: ["Rock.md"], total: 3) { _ in
    let attempt = attempts.withLock { $0 += 1; return $0 }
    if attempt == 1 { throw VaultError.Unavailable }
  }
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
