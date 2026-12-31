import SwiftUI

/// A slow save must finish before the next compares its original bytes.
actor DraftWriter {
  private let vault: MobileVault
  private let path: String
  nonisolated let writes: MobileDraftWrites
  private var revision = 0

  init(vault: MobileVault, path: String, original: String) {
    self.vault = vault
    self.path = path
    writes = MobileDraftWrites(expected: original)
  }

  @discardableResult
  func checkForChanges(_ local: String) throws -> DraftReconciliation {
    let current = try vault.readText(path: path)
    let decision = writes.reconcile(current: current, local: local)
    if decision == .conflict { throw VaultError.Conflict }
    return decision
  }

  func save(_ source: String, revision: Int) throws {
    guard revision >= self.revision else { return }
    self.revision = revision
    if writes.pending() != nil { try checkForChanges(source) }
    guard let expected = writes.begin(local: source) else { return }
    do {
      try vault.save(path: path, expected: expected, data: source)
      writes.confirm()
    } catch VaultError.Conflict {
      if try checkForChanges(source) == .retry { throw VaultError.Unavailable }
    }
  }

  func attach(_ name: String, data: Data, folder: String) throws -> String {
    let path = try vault.availableSharedPath(folder: folder, filename: name)
    let saved = try vault.saveCopyBytes(path: path, data: data)
    guard (saved as NSString).deletingLastPathComponent == folder else { throw VaultError.Unavailable }
    return sharedAttachmentMarkdown(filename: (saved as NSString).lastPathComponent)
  }

  func copy(_ source: String) throws -> String {
    try vault.saveCopy(path: path, data: source)
  }
}

@MainActor @Observable
final class NoteDraft {
  let entry: Entry
  @ObservationIgnored private(set) var cursor: Int
  private let writer: DraftWriter
  private let stored: FileDraft<StoredText>
  @ObservationIgnored private weak var controls: EditorControls?
  @ObservationIgnored private var pending: Task<Void, Never>?
  @ObservationIgnored private var revision = 0
  private(set) var source: String
  private(set) var error: VaultError?
  private(set) var finishing = false

  init(entry: Entry, source: String, cursor: Int, folder: OpenFolder) {
    self.entry = entry
    let storage = FileDraft<StoredText>(folder, entry)
    stored = storage
    let copy = storage.read()
    let text = copy?.text ?? source
    self.source = text
    self.cursor = min(cursor, text.utf16.count)
    writer = DraftWriter(vault: folder.vault, path: entry.path, original: copy?.original ?? source)
    if copy != nil {
      switch writer.writes.reconcile(current: source, local: text) {
      case .saved: storage.clear()
      case .retry: edited(text)
      case .conflict: error = .Conflict
      }
    }
  }

  func rememberCursor(_ location: Int) { if location != NSNotFound { cursor = location } }
  func connect(_ controls: EditorControls) { self.controls = controls }
  func jump(_ offset: Int) { controls?.jump(offset) }

  func attach(_ name: String, data: Data) async throws -> String {
    try await writer.attach(name, data: data, folder: entry.parent)
  }

  func edited(_ text: String) {
    source = text
    revision += 1
    pending?.cancel()
    pending = Task {
      try? await Task.sleep(for: .milliseconds(450))
      if !Task.isCancelled { await persist() }
    }
  }

  func flush() {
    guard !finishing else { return }
    pending?.cancel()
    storeChanges()
    pending = Task { await persist() }
  }

  private func storeChanges() {
    if let original = writer.writes.checkpoint(local: source) {
      stored.save(StoredText(original: original, text: source))
    } else { stored.clear() }
  }

  private func persist() async {
    guard !finishing, !Task.isCancelled else { return }
    storeChanges()
    guard error != .Conflict else { return }
    let version = revision
    let text = source
    do {
      try await writer.save(text, revision: version)
      guard !finishing else { return }
      storeChanges()
      if version == revision && error != .Conflict { error = nil }
    } catch {
      guard version == revision, !Task.isCancelled else { return }
      self.error = error as? VaultError ?? .Unavailable
      if self.error != .Conflict {
        pending = Task { [weak self] in
          do { try await Task.sleep(for: .seconds(3)) } catch { return }
          await self?.persist()
        }
      }
    }
  }

  func settleForConflict() async -> Bool {
    guard !finishing, error == nil else { return false }
    let version = revision
    await pending?.value
    guard !finishing, error == nil, !Task.isCancelled else { return false }
    await compareWithDisk()
    return !finishing && error == nil && revision == version && writer.writes.checkpoint(local: source) == nil
  }

  func checkForChanges() {
    guard !finishing, error != .Conflict else { return }
    Task { await compareWithDisk() }
  }

  private func compareWithDisk() async {
    do {
      try await writer.checkForChanges(source)
      if !finishing { storeChanges() }
    } catch { if !finishing { self.error = error as? VaultError ?? .Unavailable } }
  }

  func reloadFailed() {
    finishing = false
    error = .Unavailable
  }

  func useOtherVersion(done: @escaping (String) -> Void) {
    guard !finishing else { return }
    pending?.cancel()
    finishing = true
    controls?.resign()
    stored.clear()
    done(entry.path)
  }

  func finish(copy: Bool, failed: @escaping () -> Void = {}, done: @escaping (String) -> Void) {
    guard !finishing else { return }
    guard copy || error != .Conflict else { failed(); return }
    controls?.resign()
    pending?.cancel()
    finishing = true
    storeChanges()
    let previousError = error
    error = nil
    Task {
      do {
        if copy {
          let path = try await writer.copy(source)
          stored.clear()
          done(path)
        } else {
          if previousError != nil { try await writer.checkForChanges(source) }
          try await writer.save(source, revision: revision)
          stored.clear()
          done(entry.path)
        }
      } catch {
        finishing = false
        self.error = copy && previousError == .Conflict ? .Conflict : (error as? VaultError ?? .Unavailable)
        if self.error != .Conflict { flush() }
        failed()
      }
    }
  }
}
