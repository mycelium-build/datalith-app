import Foundation
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import DatalithDuo

@Test func browserShareSavesTheLinkInsteadOfItsIcon() async throws {
  let directory = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: directory) }
  let provider = try FolderProvider(root: directory)
  let vault = MobileVault(provider: provider, readOnly: false)
  let address = "https://example.org/garden"
  let page = try #require(URL(string: address))
  let icon = try #require(UIImage(systemName: "globe"))
  let item = NSExtensionItem()
  item.attachments = [
    NSItemProvider(object: icon),
    NSItemProvider(object: page as NSURL),
  ]
  let share = try await IncomingShare.read([item])
  try share.save(in: vault, folder: "", title: "Garden", caption: "")
  #expect(try provider.list().map(\.path) == ["Garden.md"])
  let note = try vault.readText(path: "Garden.md")
  #expect(note.contains("source: \"\(address)\""))
  #expect(note.hasSuffix(address))
}

@MainActor @Test func sharingAQuoteKeepsItsLink() async throws {
  let item = NSExtensionItem()
  item.attributedContentText = NSAttributedString(string: "Fresh bread")
  let url = try #require(URL(string: "https://example.org/bread"))
  item.attachments = [NSItemProvider(object: url as NSURL)]
  let share = try await IncomingShare.read([item])
  #expect(share.text.contains("Fresh bread"))
  #expect(share.text.contains(url.absoluteString))
}

@Test func safariClipKeepsTheRenderedPropertiesAndBody() async throws {
  let directory = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: directory) }
  let provider = try FolderProvider(root: directory)
  let vault = MobileVault(provider: provider, readOnly: false)
  let url = "https://example.org/seed"
  let body = "Highlights:\n\n---\n\n## Germination\n\nKeep the soil **moist**."
  let properties = ["title": "Seeds", "author": "Camille", "tags": "clips", "source": url,
    "created": "2026-01-02T03:04:05Z", "description": "First leaves", "image": ""]
  let result: [String: Any] = ["url": url, "title": "Seeds", "properties": properties, "content": body]
  let bytes = try NSKeyedArchiver.archivedData(
    withRootObject: [NSExtensionJavaScriptPreprocessingResultsKey: result], requiringSecureCoding: true)
  let item = NSExtensionItem()
  let page = NSItemProvider()
  page.registerDataRepresentation(for: .propertyList, visibility: .all) { completion in
    completion(bytes, nil)
    return nil
  }
  item.attachments = [NSItemProvider(object: url as NSString), page]
  let share = try await IncomingShare.read([item])
  #expect(share.title == "Seeds")
  try share.save(in: vault, folder: "", title: "My garden", caption: "")
  let note = try vault.readText(path: "My garden.md")
  #expect(note == """
    ---
    author: "Camille"
    created: "2026-01-02T03:04:05Z"
    description: "First leaves"
    image: ""
    source: "\(url)"
    tags: "clips"
    title: "Seeds"
    ---

    \(body)
    """)
}

@Test func unreadableSafariPageIsExplicitlyLinkOnly() throws {
  let url = "https://example.org/login"
  let clip = try #require(IncomingShare.processed(["url": url, "title": "Sign in"], suggested: ""))
  guard case .linkOnly = clip.page else { Issue.record("Missing link-only warning"); return }
  #expect(clip.text == url)
}
