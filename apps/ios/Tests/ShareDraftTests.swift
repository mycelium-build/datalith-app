import Foundation
import Testing
@testable import DatalithDuo

private struct ShareVault {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  var rules: URL { root.appending(path: ".datalith/dev/folders.toml") }

  init(folders: [String], rules text: String?) throws {
    for folder in folders + [".datalith/dev"] {
      try FileManager.default.createDirectory(at: root.appending(path: folder), withIntermediateDirectories: true)
    }
    if let text { try Data(text.utf8).write(to: rules) }
  }

  func saved() throws -> SavedFolder { try SavedFolder(root, cloud: false) }
  func remove() { try? FileManager.default.removeItem(at: root) }

  static func inboxes(_ paths: String...) -> String {
    paths.map { "[[purpose]]\npath = \"\($0)\"\ninbox = true\n" }.joined()
  }

  /// Holds the rules file the way another app writing it would, until the returned closure is called.
  func holdRules() async -> @Sendable () -> Void {
    let release = DispatchSemaphore(value: 0)
    await withCheckedContinuation { held in
      Thread.detachNewThread { [rules] in
        var failure: NSError?
        NSFileCoordinator().coordinate(writingItemAt: rules, options: [], error: &failure) { _ in
          held.resume()
          release.wait()
        }
      }
    }
    return { release.signal() }
  }
}

@MainActor private func wait(until ready: () -> Bool) async throws {
  for _ in 0..<100 where !ready() { try await Task.sleep(for: .milliseconds(50)) }
  try #require(ready())
}

@MainActor @Test func inboxesComeFirstAndTheFirstOneIsSelected() async throws {
  let vault = try ShareVault(folders: ["Archive", "Clips", "Later", "Projects"],
    rules: ShareVault.inboxes("Later", "Clips", "Gone"))
  defer { vault.remove() }
  let draft = ShareDraft()
  try await draft.open(vault.saved())
  try await wait { draft.folder == "Clips" }
  #expect(draft.folders == ["Clips", "Later", "", "Archive", "Projects"])
}

@MainActor @Test func theLastDestinationIsKeptOnlyWhenItIsAnInbox() async throws {
  let vault = try ShareVault(folders: ["Archive", "Clips", "Later"], rules: ShareVault.inboxes("Clips", "Later"))
  defer { vault.remove() }
  let saved = try vault.saved()
  let previous = UserDefaults.standard.dictionary(forKey: "lastShare")
  defer { UserDefaults.standard.set(previous, forKey: "lastShare") }
  for (last, expected) in [("Later", "Later"), ("Archive", "Clips"), ("", "Clips"), ("Deleted", "Clips")] {
    UserDefaults.standard.set(["vault": saved.id, "folder": last], forKey: "lastShare")
    let draft = ShareDraft()
    await draft.open(saved)
    try await wait { draft.folders.first == "Clips" }
    #expect(draft.folder == expected)
  }
  try FileManager.default.removeItem(at: vault.rules)
  UserDefaults.standard.set(["vault": saved.id, "folder": "Archive"], forKey: "lastShare")
  let draft = ShareDraft()
  await draft.open(saved)
  #expect(draft.folder == "Archive")
}

@MainActor @Test(arguments: [nil, "[[purpose", "[[purpose]]\npath = \"../Outside\"\ninbox = true\n"])
func missingOrInvalidRulesKeepTheUsualFolders(rules: String?) async throws {
  let vault = try ShareVault(folders: ["Archive", "Clips"], rules: rules)
  defer { vault.remove() }
  let draft = ShareDraft()
  try await draft.open(vault.saved())
  try await Task.sleep(for: .milliseconds(300))
  #expect(draft.folders == ["", "Archive", "Clips"])
  #expect(draft.folder.isEmpty)
  #expect(draft.failure == nil)
}

@MainActor @Test func lateInboxesNeitherDelayTheFoldersNorReplaceAChoice() async throws {
  let vault = try ShareVault(folders: ["Archive", "Clips"], rules: ShareVault.inboxes("Clips"))
  defer { vault.remove() }
  let release = await vault.holdRules()
  defer { release() }
  let draft = ShareDraft()
  try await draft.open(vault.saved())
  #expect(draft.folders == ["", "Archive", "Clips"])
  draft.select("Archive")
  release()
  try await wait { draft.folders.first == "Clips" }
  #expect(draft.folder == "Archive")
}

@MainActor @Test func inboxesOfThePreviousVaultAreIgnored() async throws {
  let slow = try ShareVault(folders: ["Clips"], rules: ShareVault.inboxes("Clips"))
  let next = try ShareVault(folders: ["Archive"], rules: nil)
  defer { slow.remove(); next.remove() }
  let release = await slow.holdRules()
  defer { release() }
  let draft = ShareDraft()
  try await draft.open(slow.saved())
  // Let the read reach the held file before leaving this vault.
  try await Task.sleep(for: .milliseconds(300))
  try await draft.open(next.saved())
  release()
  try await Task.sleep(for: .milliseconds(500))
  #expect(draft.folders == ["", "Archive"])
  #expect(draft.folder.isEmpty)
}

@Test func inboxRulesAreNeverReadThroughALink() throws {
  let outside = try ShareVault(folders: ["Clips"], rules: ShareVault.inboxes("Clips"))
  let vault = try ShareVault(folders: ["Clips"], rules: nil)
  defer { outside.remove(); vault.remove() }
  try FileManager.default.createSymbolicLink(at: vault.rules, withDestinationURL: outside.rules)
  let provider = try FolderProvider(root: vault.root)
  #expect(throws: InboxError.Unavailable) { try inboxFolders(source: provider) }
  try FileManager.default.createSymbolicLink(at: vault.root.appending(path: "Linked"), withDestinationURL: outside.root)
  #expect(try !provider.isFolder(path: "Linked"))
  #expect(try !provider.isFolder(path: "Linked/Clips"))
  #expect(throws: VaultError.self) { try provider.read(path: ".datalith/dev/folders.toml") }
}
