import Foundation
import Observation

@MainActor @Observable
final class CloudDownloads {
  let total: Int
  private let paths: [String]
  private let batch: DownloadBatch
  private let catalog: MobileCatalog?
  private let listing: FolderProvider?
  private var transfer: CloudDownloads?
  private var listed = false
  @ObservationIgnored private var pending: Set<String>
  @ObservationIgnored private var background: Task<Void, Never>?
  @ObservationIgnored private var foreground: Task<Void, Error>?
  private var received = 0
  var done: Int { total - paths.count + received }
  private(set) var paused = false
  private(set) var failed: Set<String> = []
  private(set) var running = true
  private(set) var indexing = false
  var incomplete: Bool { done < total }
  var busy: Bool { running || indexing }
  var needsIndex: Bool { incomplete || indexing }

  nonisolated init(paths: [String], total: Int, batch: DownloadBatch, catalog: MobileCatalog? = nil,
    listing: FolderProvider? = nil) {
    self.listing = listing
    self.paths = paths
    self.total = total
    self.batch = batch
    self.catalog = catalog
    pending = Set(paths)
  }

  nonisolated func listedAsMissing(_ path: String) -> Bool { paths.contains(path) }

  func start() {
    guard background == nil, incomplete else { return }
    paused = false
    running = true
    failed.removeAll()
    let remaining = paths.filter(pending.contains)
    background = Task(priority: .utility) { [weak self, batch] in
      var firstPass: Task<Void, Never>?
      try? await batch.run(remaining) { arrived, failures in
        try Task.checkCancellation()
        guard let self else { return }
        self.pending.subtract(arrived)
        self.failed.subtract(arrived)
        self.failed.formUnion(failures.intersection(self.pending))
        self.update()
        // Checkpoint the available bodies while the last window downloads. The final
        // refresh still reconciles every path, including changes made during this pass.
        if firstPass == nil, remaining.count > 2 * DownloadBatch.window,
          self.pending.count <= DownloadBatch.window, !self.pending.isEmpty, let catalog = self.catalog {
          firstPass = Task.detached(priority: .utility) { try? catalog.refresh() }
        }
      }
      await firstPass?.value
      guard !Task.isCancelled else { return }
      self?.background = nil
      self?.update()
    }
  }

  func cancel() {
    paused = true
    foreground?.cancel()
    foreground = nil
    background?.cancel()
    background = nil
    update()
  }

  func handOff(to queue: CloudDownloads?) {
    transfer = queue
    listed = true
  }

  func prioritize(_ path: String) async throws {
    try Task.checkCancellation()
    if let listing {
      if await listing.available(path) { return }
      // A cached name can be tapped before the provider has identified its placeholders.
      while !listed {
        if paused || catalog?.state() == .error { throw VaultError.Unavailable }
        try await Task.sleep(for: .milliseconds(50))
      }
      try await transfer?.prioritize(path)
      return
    }
    guard pending.contains(path) else { return }
    foreground?.cancel()
    failed.remove(path)
    running = true
    let job = Task(priority: .userInitiated) { try await batch.open(path) }
    foreground = job
    defer {
      if !job.isCancelled {
        foreground = nil
        update()
      }
    }
    do {
      try await job.value
      if job.isCancelled { throw CancellationError() }
      try Task.checkCancellation()
      pending.remove(path)
      failed.remove(path)
    } catch {
      if !job.isCancelled && pending.contains(path) { failed.insert(path) }
      throw error
    }
  }

  private func update() {
    received = paths.count - pending.count
    if running && foreground == nil && background == nil {
      indexing = !incomplete
      running = false
    }
  }

  func indexed() { indexing = false }
}
