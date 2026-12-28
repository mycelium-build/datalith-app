import SwiftUI

/// A slow save must finish before the next compares its original bytes.
actor DraftWriter {
  private let vault: MobileVault
  private let path: String
  private var saved: String
  private var revision = 0

  init(vault: MobileVault, path: String, original: String) {
    self.vault = vault
    self.path = path
    saved = original
  }

  func checkForChanges() throws {
    let current = try vault.readText(path: path)
    if !current.utf8.elementsEqual(saved.utf8) { throw VaultError.Conflict }
  }

  func save(_ source: String, revision: Int) throws {
    guard revision >= self.revision else { return }
    self.revision = revision
    guard !source.utf8.elementsEqual(saved.utf8) else { return }
    try vault.save(path: path, expected: saved, data: source)
    saved = source
  }

  func attach(_ name: String, data: Data, folder: String) throws -> String {
    let path = try vault.availableSharedPath(folder: folder, filename: name)
    let saved = try vault.saveCopyBytes(path: path, data: data)
    guard (saved as NSString).deletingLastPathComponent == folder else { throw VaultError.Unavailable }
    return sharedAttachmentMarkdown(filename: (saved as NSString).lastPathComponent)
  }

  func copy(_ source: String) throws -> String {
    let copy = try vault.saveCopy(path: path, data: source)
    revision = .max
    return copy
  }
}

@MainActor @Observable
final class NoteDraft {
  let entry: Entry
  @ObservationIgnored private(set) var cursor: Int
  let original: String
  private let writer: DraftWriter
  @ObservationIgnored private weak var controls: EditorControls?
  @ObservationIgnored private var pending: Task<Void, Never>?
  @ObservationIgnored private var revision = 0
  private(set) var source: String
  private(set) var error: VaultError?
  private(set) var finishing = false

  init(entry: Entry, source: String, cursor: Int, vault: MobileVault) {
    self.entry = entry
    self.source = source
    self.original = source
    self.cursor = min(cursor, source.utf16.count)
    writer = DraftWriter(vault: vault, path: entry.path, original: source)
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
    guard error == nil else { return }
    pending = Task {
      try? await Task.sleep(for: .milliseconds(450))
      if !Task.isCancelled { await persist() }
    }
  }

  func flush() {
    guard !finishing, error == nil else { return }
    pending?.cancel()
    pending = Task { await persist() }
  }

  private func persist() async {
    let version = revision
    do { try await writer.save(source, revision: version) }
    catch {
      if version == revision && !Task.isCancelled { self.error = error as? VaultError ?? .Unavailable }
    }
  }

  func checkForChanges() {
    guard !finishing else { return }
    Task {
      do { try await writer.checkForChanges() }
      catch { if !finishing { self.error = error as? VaultError ?? .Unavailable } }
    }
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
    done(entry.path)
  }

  func finish(copy: Bool, done: @escaping (String) -> Void) {
    guard !finishing else { return }
    controls?.resign()
    pending?.cancel()
    finishing = true
    let retrying = error != nil
    error = nil
    Task {
      do {
        if copy {
          done(try await writer.copy(source))
        } else {
          if retrying { try await writer.checkForChanges() }
          try await writer.save(source, revision: revision)
          done(entry.path)
        }
      } catch {
        finishing = false
        self.error = error as? VaultError ?? .Unavailable
      }
    }
  }
}
