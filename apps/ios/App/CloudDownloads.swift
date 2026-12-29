import Foundation
import Observation

/// Keep one slot free for the file being opened. A submitted request owns its slot
/// until the bytes are local, even when iCloud accepts it immediately.
@MainActor @Observable
final class CloudDownloads {
  let total: Int
  private let paths: [String]
  private let transfer: @Sendable (String) async throws -> Void
  @ObservationIgnored private var active: [String: Task<Void, Error>] = [:]
  @ObservationIgnored private var next = 0
  @ObservationIgnored private var pending: Set<String>
  private var received = 0
  private(set) var paused = false
  private(set) var failed: Set<String> = []
  @ObservationIgnored private var foreground: String?
  private(set) var running = true

  var done: Int { total - paths.count + received }
  var incomplete: Bool { done < total }

  nonisolated init(paths: [String], total: Int, transfer: @escaping @Sendable (String) async throws -> Void) {
    self.paths = paths
    self.total = total
    self.transfer = transfer
    self.pending = Set(paths)
  }

  nonisolated func listedAsMissing(_ path: String) -> Bool { paths.contains(path) }

  func start() {
    paused = false
    failed.removeAll()
    next = 0
    fill()
  }

  func cancel() {
    running = false
    paused = true
    foreground = nil
    for task in active.values { task.cancel() }
    active.removeAll()
  }

  func prioritize(_ path: String) async throws {
    try Task.checkCancellation()
    guard pending.contains(path) else { return }
    if let previous = foreground, previous != path, active[path] == nil {
      active.removeValue(forKey: previous)?.cancel()
      next = 0
    }
    failed.remove(path)
    running = true
    foreground = path
    let job = active[path] ?? submit(path, priority: .userInitiated)
    try await job.value
    try Task.checkCancellation()
  }

  private func fill() {
    while !paused && active.count < 7 && next < paths.count {
      let path = paths[next]
      next += 1
      if pending.contains(path), active[path] == nil, !failed.contains(path) {
        _ = submit(path, priority: .utility)
      }
    }
    running = !active.isEmpty
  }

  private func submit(_ path: String, priority: TaskPriority) -> Task<Void, Error> {
    let job = Task(priority: priority) { [weak self, transfer] in
      do {
        try Task.checkCancellation()
        try await transfer(path)
        try Task.checkCancellation()
        self?.pending.remove(path)
        self?.received += 1
      } catch {
        if !Task.isCancelled { self?.finish(path, failed: true) }
        throw error
      }
      self?.finish(path, failed: false)
    }
    active[path] = job
    return job
  }

  private func finish(_ path: String, failed: Bool) {
    active[path] = nil
    if foreground == path { foreground = nil }
    if failed { self.failed.insert(path) }
    fill()
  }
}
