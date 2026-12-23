import CryptoKit
import Observation
import UIKit

@MainActor @Observable final class Autosave {
  struct Draft: Codable {
    let expected: String
    let value: String
    var saving: String?
    var identity: String?
    var path: String?
  }

  @ObservationIgnored weak var editor: UITextView?
  var entryAnchor: NoteAnchor?
  var selection = NSRange(location: 0, length: 0)
  var suggestions: [LinkSuggestion] = []

  nonisolated static func journalURL(identity: String, path: String, directory: URL) -> URL {
    let digest = SHA256.hash(data: Data((identity + "\0" + path).utf8))
    return directory.appending(
      component: digest.map { String(format: "%02x", $0) }.joined() + ".draft")
  }

  static func hasDraft(identity: String, path: String) -> Bool {
    FileManager.default.fileExists(
      atPath: journalURL(identity: identity, path: path, directory: .applicationSupportDirectory)
        .path)
  }

  weak var folder: Folder?
  var session: MobileVault
  private let path: String
  private let identity: String
  private let journal: URL
  private var saving: String?
  private var writer: Task<Void, Never>?
  private(set) var expected: String
  private(set) var value: String
  private(set) var failure: VaultError?
  var notify: ((VaultError) -> Void)?

  init(
    session: MobileVault, identity: String, path: String, source: String, missing: Bool = false,
    directory: URL = .applicationSupportDirectory
  ) throws {
    self.session = session
    self.path = path
    self.identity = identity
    journal = Self.journalURL(identity: identity, path: path, directory: directory)
    expected = source
    value = source
    if FileManager.default.fileExists(atPath: journal.path) {
      let draft = try JSONDecoder().decode(Draft.self, from: Data(contentsOf: journal))
      if !missing && draft.value.utf8.elementsEqual(source.utf8) {
        try discard()
      } else {
        value = draft.value
        if !missing, let saving = draft.saving, saving.utf8.elementsEqual(source.utf8) {
          expected = source
        } else {
          expected = draft.expected
        }
        if missing || !source.utf8.elementsEqual(expected.utf8) { failure = .Conflict }
      }
    }
  }

  func discard() throws {
    if FileManager.default.fileExists(atPath: journal.path) {
      try FileManager.default.removeItem(at: journal)
    }
  }

  private func checkpoint() throws {
    let draft = Draft(expected: expected, value: value, saving: saving, identity: identity, path: path)
    try JSONEncoder().encode(draft).write(to: journal, options: .atomic)
  }

  func edit(_ text: String) {
    value = text
    do { try checkpoint() } catch { notify?(.Unavailable) }
    start()
  }

  private func start() {
    guard writer == nil, failure == nil else { return }
    writer = Task {
      defer { writer = nil }
      do {
        while !expected.utf8.elementsEqual(value.utf8) {
          let next = value
          saving = next
          try checkpoint()
          do {
            try await folder?.waitForCurrent(path, timeout: .seconds(5))
          } catch {
            let tree = try await Task.detached { [session] in try session.entries() }.value
            guard tree.contains(where: { $0.path == path }) else { throw VaultError.Conflict }
            throw VaultError.Unavailable
          }
          try await Task.detached { [session, path, expected] in
            do {
              if (path as NSString).pathExtension.lowercased() == "base" {
                try BaseSource.save(next, path: path, expected: expected, vault: session)
              } else {
                try session.save(path: path, expected: expected, data: next)
              }
            } catch {
              if let current = try? session.readText(path: path),
                current.utf8.elementsEqual(next.utf8)
              {
                return
              }
              guard (error as? VaultError) == .Unavailable else { throw error }
              let tree = try session.entries()
              guard tree.contains(where: { $0.path == path }) else { throw VaultError.Conflict }
              throw VaultError.Unavailable
            }
          }.value
          expected = next
          saving = nil
        }
        try discard()
      } catch {
        let reason = error as? VaultError ?? .Unavailable
        failure = reason
        notify?(reason)
      }
    }
  }

  func checkDownloadedVersion() async throws {
    guard await flush() else { return }
    let previous = expected
    let current = try await Task.detached { [session, path] in
      try session.readText(path: path)
    }.value
    guard !Task.isCancelled, writer == nil, previous.utf8.elementsEqual(expected.utf8),
      !current.utf8.elementsEqual(expected.utf8)
    else { return }
    failure = .Conflict
    notify?(.Conflict)
  }

  func flush() async -> Bool {
    if failure == .Unavailable { failure = nil }
    start()
    await writer?.value
    return failure == nil && expected.utf8.elementsEqual(value.utf8)
  }

  func reload() async throws -> String {
    let source = try await Task.detached { [session, path] in
      try session.readText(path: path)
    }.value
    if !source.utf8.elementsEqual(value.utf8) {
      _ = try await copy()
    } else {
      try discard()
    }
    return source
  }

  func copy() async throws -> String {
    let copy = try await Task.detached { [session, path, value] in
      try session.saveCopy(path: path, data: value)
    }.value
    try discard()
    return copy
  }
}
