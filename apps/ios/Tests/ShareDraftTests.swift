import Foundation
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import DatalithDuo

private struct ShareVault {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  var rules: URL { root.appending(path: ".datalith/folders.toml") }

  init(folders: [String], rules text: String?) throws {
    for folder in folders + [".datalith"] {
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
  #expect(throws: VaultError.self) { try provider.read(path: ".datalith/folders.toml") }
}

private protocol SafariItem {
  init(item: NSSecureCoding?, typeIdentifier: String?)
}

extension NSItemProvider: SafariItem {}

@Test(arguments: [false, true])
func safariSuppliesPreprocessingAsDictionaryOrPropertyList(serialized: Bool) async throws {
  let result: [String: Any] = ["url": "https://example.org/seed", "title": "Seeds",
    "properties": ["author": "Camille"], "content": "Keep the soil **moist**."]
  let info = [NSExtensionJavaScriptPreprocessingResultsKey: result] as NSDictionary
  let value: NSSecureCoding = serialized
    ? try PropertyListSerialization.data(fromPropertyList: info, format: .binary, options: 0) as NSData
    : info
  let item = NSExtensionItem()
  let provider: SafariItem.Type = NSItemProvider.self
  item.attachments = [try #require(provider.init(item: value, typeIdentifier: UTType.propertyList.identifier) as? NSItemProvider)]
  let share = try await IncomingShare.read([item])
  guard case let .captured(properties, body) = share.page else { Issue.record("Missing Safari capture"); return }
  #expect(properties["author"] == "Camille")
  #expect(body == "Keep the soil **moist**.")
}

@MainActor @Test(arguments: [false, true])
func browserTitleDoesNotCancelPageLoading(attributed: Bool) async throws {
  let url = try #require(URL(string: "https://fr.wikipedia.org/wiki/Jardin"))
  let title = "Jardin — Wikipédia"
  let item = NSExtensionItem()
  item.attachments = [NSItemProvider(object: url as NSURL)]
  if attributed { item.attributedContentText = NSAttributedString(string: title) }
  else { item.attachments?.append(NSItemProvider(object: title as NSString)) }
  let pending = try await IncomingShare.read([item])
  guard case let .load(address) = pending.page else { Issue.record("Page load discarded"); return }
  #expect(address == url)
  let page = IncomingShare(title: title, text: url.absoluteString, page: .captured(properties: [:], content: "Article"))
  guard case let .captured(_, body) = page.includingSelection(from: pending).page else {
    Issue.record("Missing capture")
    return
  }
  #expect(body == "Article")
}

@MainActor @Test func selectedLinesSurvivePageLoading() async throws {
  let url = try #require(URL(string: "https://example.org/bread"))
  let item = NSExtensionItem()
  item.attachments = [NSItemProvider(object: url as NSURL)]
  item.attributedContentText = NSAttributedString(string: "Fresh bread\nJust baked")
  let pending = try await IncomingShare.read([item])
  let page = IncomingShare(title: "Bakery", text: url.absoluteString, page: .captured(properties: [:], content: "Article"))
  guard case let .captured(_, body) = page.includingSelection(from: pending).page else {
    Issue.record("Missing capture")
    return
  }
  #expect(body == "> Fresh bread\n> Just baked\n\nArticle")
}
