import ImageIO
import SwiftUI

struct LoadedImage<Content: View>: View {
  let source: Destination?
  @ViewBuilder let content: (UIImage?, Bool) -> Content
  @Environment(\.noteProvider) private var provider
  @Environment(\.imageSizes) private var sizes
  @State private var bitmap: UIImage?
  @State private var failed = false
  @State private var visible = false

  var body: some View {
    content(bitmap, failed)
      .onScrollVisibilityChange(threshold: 0.01) { visible = $0 }
      .task(id: visible || source?.path != nil) {
        guard let source else { return }
        guard visible || source.path != nil else {
          bitmap = nil
          return
        }
        await load(source)
        // A file can be listed before its contents arrive.
        guard failed, let path = source.path, !Task.isCancelled else { return }
        try? await provider?.followDownloads([path]) { @MainActor in await load(source) }
      }
  }

  private func load(_ source: Destination) async {
    let image = await Self.read(source, provider: provider)
    guard !Task.isCancelled else { return }
    if let image { sizes?[source] = image.size }
    bitmap = image
    failed = image == nil
  }

  private static func read(_ source: Destination, provider: FolderProvider?) async -> UIImage? {
    if let path = source.path {
      let data = await Task.detached { try? provider?.read(path: path) }.value
      guard let data, !Task.isCancelled else { return nil }
      return UIImage(data: data)
    }
    guard let url = WebImage.url(source) else { return nil }
    return try? await WebImage.load(url)
  }
}

enum WebImage {
  static let byteLimit = 8 * 1024 * 1024
  static let session: URLSession = {
    let configuration = URLSessionConfiguration.default
    configuration.httpCookieStorage = nil
    configuration.httpShouldSetCookies = false
    configuration.urlCredentialStorage = nil
    configuration.timeoutIntervalForRequest = 8
    configuration.timeoutIntervalForResource = 15
    configuration.httpMaximumConnectionsPerHost = 4
    return URLSession(configuration: configuration)
  }()

  static func url(_ source: Destination) -> URL? {
    guard case .external = source, let url = source.url(target: nil),
      url.user == nil, url.password == nil, url.host?.isEmpty == false else { return nil }
    return url
  }

  static func load(_ url: URL) async throws -> UIImage? {
    let (bytes, response) = try await session.bytes(from: url)
    defer { bytes.task.cancel() }
    guard let response = response as? HTTPURLResponse, accepts(response) else { return nil }
    return try await withTaskCancellationHandler {
      let data = try await read(bytes)
      try Task.checkCancellation()
      return thumbnail(data)
    } onCancel: {
      bytes.task.cancel()
    }
  }

  private static func read(_ bytes: URLSession.AsyncBytes) async throws -> Data {
    var data = Data()
    for try await byte in bytes {
      guard data.count < byteLimit else { throw URLError(.dataLengthExceedsMaximum) }
      data.append(byte)
    }
    return data
  }

  static func accepts(_ response: HTTPURLResponse) -> Bool {
    (200...299).contains(response.statusCode) && response.expectedContentLength <= byteLimit
      && response.mimeType?.hasPrefix("image/") == true
  }

  static func thumbnail(_ data: Data) -> UIImage? {
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: 2048,
    ]
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
      let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let width = properties[kCGImagePropertyPixelWidth] as? Int,
      let height = properties[kCGImagePropertyPixelHeight] as? Int,
      width > 0, height > 0, width <= 100_000_000 / height,
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
    return UIImage(cgImage: image)
  }
}
