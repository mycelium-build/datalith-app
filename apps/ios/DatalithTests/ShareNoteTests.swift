import SwiftUI
import XCTest

@testable import Datalith

final class ShareNoteTests: XCTestCase {
  private let directory = URL.temporaryDirectory.appending(component: UUID().uuidString)
  private var root: URL { directory.appending(component: "Field notes") }
  private let identity = UUID().uuidString

  override func setUpWithError() throws {
    try FileManager.default.createDirectory(at: root.appending(component: "Inbox"), withIntermediateDirectories: true)
    let grant = ShareVault(id: identity, name: "Field notes", location: "Local", bookmark: try root.bookmarkData())
    try JSONEncoder().encode([grant]).write(to: directory.appending(component: "vaults.json"))
  }

  override func tearDownWithError() throws { try FileManager.default.removeItem(at: directory) }

  func testReceiveURLTextAndAttachment() async throws {
    let grant = try XCTUnwrap(ShareVault.read(from: directory).first)
    let session = try grant.session()
    let destination = ShareDestination(id: identity, folder: "Inbox")
    try destination.remember(in: directory)
    XCTAssertEqual(ShareDestination.last(in: directory), destination)
    let original = "A line\r\n🌲  "
    let body = try await ShareContent.load(NSItemProvider(object: original as NSString))
    let url = try XCTUnwrap(URL(string: "https://example.org/field"))
    let link = try await ShareContent.load(NSItemProvider(object: url as NSURL))
    let path = try body.save(in: session, folder: "Inbox", title: "Day")
    let next = try link.save(in: session, folder: "Inbox", title: "Day")
    XCTAssertNotEqual(path, next)
    XCTAssertTrue(try session.readText(path: path).hasSuffix(original))
    XCTAssertTrue(try session.readText(path: next).contains("source: \"https://example.org/field\""))
    let file = directory.appending(component: "image.png")
    let bytes = Data([0, 1, 0xff])
    try bytes.write(to: file)
    let attachment = try await ShareContent.load(NSItemProvider(object: file as NSURL))
    _ = try attachment.save(in: session, folder: "Inbox", title: "Image")
    XCTAssertEqual(try Data(contentsOf: root.appending(path: "Inbox/image.png")), bytes)
    let docs = ShareVault(id: "documentation", name: "Documentation", location: "", bookmark: grant.bookmark)
    XCTAssertThrowsError(try docs.session())
    try JSONEncoder().encode([docs]).write(to: directory.appending(component: "vaults.json"))
    XCTAssertTrue(try ShareVault.read(from: directory).isEmpty)
  }

  @MainActor func testSharePresentation() async throws {
    let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
    let window = UIWindow(windowScene: scene)
    defer { window.isHidden = true }
    let link = try XCTUnwrap(URL(string: "https://example.org/walk"))
    let provider = NSItemProvider(object: link as NSURL)
    provider.suggestedName = "Morning walk"
    for (name, style, size) in [("light", ColorScheme.light, DynamicTypeSize.large),
                                ("dark", .dark, .large), ("large", .light, .accessibility3)] {
      let form = ShareNote(directory: directory, providers: [provider]) { _ in XCTFail("No save requested") }
      let host = UIHostingController(rootView: form.environment(\.colorScheme, style).dynamicTypeSize(size))
      window.rootViewController = host
      window.isHidden = false
      window.layoutIfNeeded()
      try await Task.sleep(for: .milliseconds(650))
      let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
        window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
      }
      let attachment = XCTAttachment(image: image)
      attachment.lifetime = .keepAlways
      attachment.name = "share-" + name
      add(attachment)
      XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "Inbox").path).isEmpty)
    }
  }
}

extension ShareNoteTests {
  func testFileSizeBeforeStagingAndExclusivePublication() async throws {
    let source = directory.appending(component: "Sample.pdf")
    let limit = sharedFileLimitBytes()
    try Data("Header".utf8).write(to: source)
    let handle = try FileHandle(forWritingTo: source)
    try handle.truncate(atOffset: limit + 1)
    let provider = NSItemProvider(object: source as NSURL)
    do {
      _ = try await ShareContent.load(provider)
      XCTFail("Oversized share accepted")
    } catch SharedFile.Failure.tooLarge {
      XCTAssertTrue(text(key: .sharedFileTooLarge).contains("20 MB"))
    }
    XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "Inbox").path).isEmpty)
    try handle.truncate(atOffset: limit)
    try handle.close()
    let content = try await ShareContent.load(provider)
    guard case .file(let file) = content else { return XCTFail("Expected a file") }
    XCTAssertEqual(file.url.deletingLastPathComponent().standardizedFileURL, SharedFile.directory.standardizedFileURL)
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    let original = root.appending(path: "Inbox/Sample.pdf")
    try Data("Keep".utf8).write(to: original)
    _ = try content.save(in: session, folder: "Inbox", title: "Test")
    XCTAssertEqual(try Data(contentsOf: original), Data("Keep".utf8))
    XCTAssertTrue(FileManager.default.contentsEqual(atPath: source.path, andPath: root.appending(path: "Inbox/Sample 1.pdf").path))
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "Inbox").path).sorted(),
                   ["Sample 1.pdf", "Sample.pdf", "Test.md"])
  }
}

extension ShareNoteTests {
  func testSharedDocumentsAndCombinedTextAndURL() async throws {
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    for (name, title, expected, body) in [
      ("Old.md", "New", "New.md", "---\r\ntitle: Mine\r\n---\r\nBody  "),
      ("List.todotxt", "Trip", "Trip.todotxt", "(A) Map +trip\nx 2026-01-01 Boots\n"),
    ] {
      let file = directory.appending(component: name)
      try Data(body.utf8).write(to: file)
      let item = try await ShareContent.load([NSItemProvider(object: file as NSURL)])
      try FileManager.default.removeItem(at: file)
      let path = try item.save(in: session, folder: "", title: title)
      XCTAssertEqual(path, expected)
      XCTAssertEqual(try Data(contentsOf: root.appending(path: path)), Data(body.utf8))
    }
    let url = try XCTUnwrap(URL(string: "https://www.example.org/walk"))
    let link = NSItemProvider(object: url as NSURL)
    let quote = NSItemProvider(object: "A walk  " as NSString)
    for pair in [[link, quote], [quote, link]] {
      let item = try await ShareContent.load(pair)
      let path = try item.save(in: session, folder: "", title: "Quote")
      XCTAssertTrue(try session.readText(path: path).hasSuffix("A walk  \n\n" + url.absoluteString))
    }
    XCTAssertEqual(sharedNoteTitle(title: "", content: url.absoluteString), "example.org")
  }

  func testAttachmentRetryWithFreshSessionAndOccupiedNote() async throws {
    let grant = try XCTUnwrap(ShareVault.read(from: directory).first)
    let file = directory.appending(component: "Photo 12:30.jpg")
    try Data([1, 2, 3]).write(to: file)
    let item = try await ShareContent.load(NSItemProvider(object: file as NSURL))
    let refusal = root.appending(path: "Inbox/Trip.md")
    try FileManager.default.createSymbolicLink(at: refusal, withDestinationURL: file)
    XCTAssertThrowsError(try item.save(in: grant.session(), folder: "Inbox", title: "Trip"))
    XCTAssertEqual(try Data(contentsOf: root.appending(path: "Inbox/Photo 12-30.jpg")), Data([1, 2, 3]))
    let path = try item.save(in: grant.session(), folder: "Inbox", title: "Retry")
    XCTAssertTrue(try grant.session().readText(path: path).contains("Photo 12-30.jpg"))
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "Inbox").path).sorted(),
                   ["Photo 12-30.jpg", "Retry.md", "Trip.md"])
    XCTAssertEqual(try Data(contentsOf: file), Data([1, 2, 3]))
  }
}

extension ShareNoteTests {
  func testFirstShareWithoutAnAttachment() throws {
    let stage = directory.appending(component: "Temporary")
    let session = ShareSession(folder: Folder(root: root, shareDirectory: stage))
    XCTAssertFalse(FileManager.default.fileExists(atPath: stage.path))
    let body = ShareContent.body("First share")
    let path = try body.save(in: session, folder: "Inbox", title: "Day")
    XCTAssertTrue(try session.readText(path: path).hasSuffix("First share"))
    XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: stage.path).isEmpty)
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "Inbox").path), ["Day.md"])
  }
}

extension ShareNoteTests {
  func testFileWithCaptionAndRepeatedMetadata() async throws {
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    let file = directory.appending(component: "River.jpg")
    let bytes = Data([1, 0, 3])
    try bytes.write(to: file)
    let attachment = NSItemProvider(object: file as NSURL)
    let quote = NSItemProvider(object: "A walk  " as NSString)
    for (index, pair) in [([attachment, quote], ["A walk  "]), ([attachment], ["A walk  "]),
                          ([quote, attachment], ["River.jpg"]), ([attachment], ["River.jpg"])].enumerated() {
      let folder = "Inbox/Trip" + String(index)
      try FileManager.default.createDirectory(at: root.appending(path: folder), withIntermediateDirectories: false)
      let content = try await ShareContent.load(pair.0, itemText: pair.1)
      let path = try content.save(in: session, folder: folder, title: "Day")
      let note = try session.readText(path: path)
      let link = sharedAttachmentMarkdown(filename: "River.jpg")
      XCTAssertTrue(note.hasSuffix(index == 3 ? link : "A walk  \n\n" + link))
      XCTAssertEqual(note.components(separatedBy: "A walk").count, index == 3 ? 1 : 2)
      XCTAssertEqual(note.components(separatedBy: "River.jpg").count, link.components(separatedBy: "River.jpg").count)
      XCTAssertEqual(try Data(contentsOf: root.appending(path: folder + "/River.jpg")), bytes)
    }
  }

  func testPreviewDoesNotReplaceLinkOrText() async throws {
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    let image = NSItemProvider(object: try XCTUnwrap(UIImage(systemName: "map")))
    let url = try XCTUnwrap(URL(string: "https://example.org/river"))
    for (provider, text) in [(NSItemProvider(object: url as NSURL), url.absoluteString),
                             (NSItemProvider(object: "A walk" as NSString), "A walk")] {
      for pair in [[image, provider], [provider, image], [provider], [image]] {
        let content = try await ShareContent.load(pair, itemText: [text])
        if text == "A walk", pair.contains(image) {
          guard case .file(let photo) = content else { return XCTFail("Missing photo") }
          let path = try content.save(in: session, folder: "Inbox", title: "Day")
          let link = sharedAttachmentMarkdown(filename: photo.name)
          XCTAssertTrue(try session.readText(path: path).hasSuffix(text + "\n\n" + link))
          let saved = root.appending(path: "Inbox").appending(component: photo.name)
          XCTAssertEqual(try Data(contentsOf: saved), try Data(contentsOf: photo.url))
          XCTAssertNotNil(UIImage(contentsOfFile: saved.path))
          try FileManager.default.removeItem(at: saved)
        } else {
          guard case .body(let body) = content else { return XCTFail("Unexpected file") }
          XCTAssertEqual(body, text)
        }
      }
    }
  }

  func testDocumentWithExtraTextIsRejectedBeforeSaving() async throws {
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    for ext in ["md", "markdown", "todotxt"] {
      let file = directory.appending(component: "Trip." + ext)
      let original = Data("Title\r\nBody  ".utf8)
      try original.write(to: file)
      let document = NSItemProvider(object: file as NSURL)
      let caption = NSItemProvider(object: "Extra" as NSString)
      for (providers, text) in [([document, caption], []), ([document], ["Extra"])] {
        do {
          _ = try await ShareContent.load(providers, itemText: text)
          XCTFail("Expected visible rejection")
        } catch VaultError.Unavailable {}
      }
      let item = try await ShareContent.load([document], itemText: [file.lastPathComponent])
      let path = try item.save(in: session, folder: "Inbox", title: ext)
      XCTAssertEqual(try Data(contentsOf: root.appending(path: path)), original)
    }
  }
}

extension ShareNoteTests {
  func testIndependentStagingDirectories() throws {
    let first = SharedFile.stagingDirectory(in: directory)
    try FileManager.default.createDirectory(at: first, withIntermediateDirectories: true)
    let pending = first.appending(component: UUID().uuidString)
    try Data("pending".utf8).write(to: pending)
    let second = SharedFile.stagingDirectory(in: directory)
    XCTAssertNotEqual(first, second)
    XCTAssertEqual(try Data(contentsOf: pending), Data("pending".utf8))
  }
}

extension ShareNoteTests {
  func testNonUTF8TextRemainsAnAttachment() throws {
    let source = directory.appending(component: "Report.txt")
    let session = try XCTUnwrap(ShareVault.read(from: directory).first).session()
    let bytes = Data([0x63, 0x61, 0x66, 0xe9])
    try bytes.write(to: source)
    let path = try SharedFile(source: source).save(in: session, folder: "Inbox", title: "Day")
    XCTAssertTrue(try session.readText(path: path).hasSuffix(sharedAttachmentMarkdown(filename: "Report.txt")))
    XCTAssertEqual(try Data(contentsOf: root.appending(path: "Inbox/Report.txt")), bytes)
  }
}
