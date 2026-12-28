import Foundation
import Testing
import UIKit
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
