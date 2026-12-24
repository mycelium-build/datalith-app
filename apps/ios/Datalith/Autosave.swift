import CryptoKit
import Observation
import UIKit

enum PrivateFiles {
  static func write<T: Encodable>(_ value: T, to url: URL) throws {
    let data = try JSONEncoder().encode(value)
    try data.write(to: url, options: [.atomic, .completeFileProtectionUnlessOpen])
  }

  private static func exclude(_ item: URL) throws {
    let values = try item.resourceValues(forKeys: [.isSymbolicLinkKey, .isExcludedFromBackupKey])
    guard values.isSymbolicLink != true, values.isExcludedFromBackup != true else { return }
    var url = item
    var attributes = URLResourceValues()
    attributes.isExcludedFromBackup = true
    try url.setResourceValues(attributes)
  }

  private static func lock(_ url: URL) throws {
    #if os(iOS)
      let manager = FileManager.default
      guard manager.fileExists(atPath: url.path) else { return }
      let info = try manager.attributesOfItem(atPath: url.path)
      guard info[.type] as? FileAttributeType == .typeRegular,
        info[.protectionKey] as? FileProtectionType != .completeUnlessOpen,
        info[.protectionKey] as? FileProtectionType != .complete else { return }
      try manager.setAttributes([.protectionKey: FileProtectionType.completeUnlessOpen], ofItemAtPath: url.path)
    #endif
  }

  static func protect(
    in directory: URL = .applicationSupportDirectory, identity: String? = nil
  ) throws {
    let manager = FileManager.default
    guard manager.fileExists(atPath: directory.path) else { return }
    let stores = directory.appending(component: "mobile-vaults")
    if identity == nil {
      for file in try manager.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
      where ["cell", "draft"].contains(file.pathExtension) {
        try lock(file)
      }
    }
    guard manager.fileExists(atPath: stores.path),
      try stores.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink != true
    else { return }
    let roots: [URL]
    if let identity {
      let key = SHA256.hash(data: Data(identity.utf8)).map { String(format: "%02x", $0) }.joined()
      roots = [stores.appending(component: key)]
    } else {
      roots = try manager.contentsOfDirectory(at: stores, includingPropertiesForKeys: nil)
    }
    for root in roots where manager.fileExists(atPath: root.path) {
      let database = root.appending(component: ".datalith")
      guard try root.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink != true,
        manager.fileExists(atPath: database.path),
        try database.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink != true
      else { continue }
      let versions = root.appending(component: "versions.json")
      if manager.fileExists(atPath: versions.path) {
        try lock(versions)
        try exclude(versions)
      }
      for url in try manager.contentsOfDirectory(at: database, includingPropertiesForKeys: nil) {
        guard try url.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink != true else { continue }
        try lock(url)
        #if os(iOS)
          if try url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true,
            let files = manager.enumerator(at: url, includingPropertiesForKeys: nil)
          {
            for case let file as URL in files { try lock(file) }
          }
        #endif
        switch url.lastPathComponent {
        case "search_index", "catalog.db", "catalog.db-wal", "catalog.db-shm", "catalog.db-journal",
          "relocation.json", "relocation-notices":
          try exclude(url)
        default: break
        }
      }
    }
  }
}

@MainActor @Observable final class Autosave {
  struct Draft: Codable {
    let expected: String
    let value: String
    var saving: String?
    var identity: String?
    var path: String?
    var renamingTo: String?
    var renamedFrom: String?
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
  let initialPath: String
  private var path: String
  private(set) var renamingTo: String?
  private var renamedFrom: String?
  var isNewNote: Bool { renamingTo != nil || renamedFrom != nil }
  private let identity: String
  private var journal: URL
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
    initialPath = path
    self.path = path
    self.identity = identity
    journal = Self.journalURL(identity: identity, path: path, directory: directory)
    expected = source
    value = source
    if FileManager.default.fileExists(atPath: journal.path) {
      let draft = try JSONDecoder().decode(Draft.self, from: Data(contentsOf: journal))
      renamedFrom = draft.renamedFrom ?? (draft.renamingTo != nil ? draft.path : nil)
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
    if renamedFrom != nil {
      journal = try Self.moveJournal(identity: identity, from: journal, to: path)
    }
    let draft = Draft(
      expected: expected, value: value, saving: saving, identity: identity, path: path,
      renamingTo: renamingTo, renamedFrom: renamedFrom)
    try PrivateFiles.write(draft, to: journal)
  }

  func beginRename(to destination: String) throws {
    guard writer == nil, failure == nil, !Self.hasDraft(identity: identity, path: destination)
    else { throw VaultError.Conflict }
    renamingTo = destination
    do { try checkpoint() } catch {
      renamingTo = nil
      throw error
    }
  }

  // The pending record is valid on either side of this atomic move, including
  // a stop before the writer checkpoints the confirmed path.
  static func moveJournal(identity: String, from: URL, to path: String) throws -> URL {
    let target = journalURL(identity: identity, path: path, directory: from.deletingLastPathComponent())
    if from.lastPathComponent != target.lastPathComponent,
      renamex_np(from.path, target.path, UInt32(RENAME_EXCL)) != 0
    {
      throw VaultError.Unavailable
    }
    return target
  }

  func finishRename(at confirmed: String) {
    renamedFrom = path
    path = confirmed
    renamingTo = nil
    do { try checkpoint() } catch { notify?(.Unavailable) }
    start()
  }

  func edit(_ text: String) {
    value = text
    do { try checkpoint() } catch { notify?(.Unavailable) }
    start()
  }

  private func start() {
    guard renamingTo == nil, writer == nil, failure == nil else { return }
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
    guard renamingTo == nil else { return false }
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
