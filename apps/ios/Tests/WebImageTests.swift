import Foundation
import Testing
import UIKit
@testable import DatalithDuo

@Test func bothWebImageFormsReachTheSameLoader() throws {
  let link = "https://example.org/cover.jpg?size=2"
  let note = NoteSource("![Cover](\(link))\n\n![[\(link)]]", path: "Clip.md",
    catalog: try documentationCatalog(), editable: false)
  let images = note.paragraphs.flatMap(\.runs).compactMap(\.media)
  #expect(images.count == 2)
  #expect(images.compactMap(WebImage.url).map(\.absoluteString) == [link, link])
  #expect(WebImage.url(.external(url: "http://example.org/p.png"))?.scheme == "http")
  #expect(WebImage.url(.external(url: "https://user:password@example.org/p.png")) == nil)
  #expect(WebImage.url(.external(url: "file:///private/p.png")) == nil)
  #expect(WebImage.url(.missing(target: link)) == nil)
}

@Test func imageRequestsUseSystemCacheWithoutCookiesAndRejectExcessData() throws {
  let config = WebImage.session.configuration
  #expect(config.urlCache === URLCache.shared)
  #expect(!config.httpShouldSetCookies)
  #expect(config.httpCookieStorage == nil)
  #expect(config.urlCredentialStorage == nil)
  #expect(config.timeoutIntervalForResource == 15)
  let url = try #require(URL(string: "https://example.org/cover"))
  func accepts(_ status: Int, _ type: String, _ size: Int) throws -> Bool {
    WebImage.accepts(try #require(HTTPURLResponse(url: url, statusCode: status, httpVersion: nil,
      headerFields: ["Content-Type": type, "Content-Length": String(size)])))
  }
  #expect(try accepts(200, "image/png", WebImage.byteLimit))
  #expect(try !accepts(200, "image/png", WebImage.byteLimit + 1))
  #expect(try !accepts(403, "image/png", 100))
  #expect(try !accepts(200, "text/html", 100))
}

@Test func webBitmapsAreDownsampledBeforeDisplay() throws {
  let format = UIGraphicsImageRendererFormat()
  format.scale = 1
  let size = CGSize(width: 4096, height: 128)
  let data = UIGraphicsImageRenderer(size: size, format: format).pngData { context in
    context.fill(CGRect(origin: .zero, size: size))
  }
  let image = try #require(WebImage.thumbnail(data))
  #expect(image.size == CGSize(width: 2048, height: 64))
  #expect(WebImage.thumbnail(Data("unavailable".utf8)) == nil)
}
