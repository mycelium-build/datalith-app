import SwiftUI

extension Color {
  /// A colour of the core's palette, given as 0xRRGGBBAA.
  init(rgba: UInt32) {
    func channel(_ shift: UInt32) -> Double { Double(rgba >> shift & 0xFF) / 255 }
    self.init(.sRGB, red: channel(24), green: channel(16), blue: channel(8), opacity: channel(0))
  }
}

extension EnvironmentValues {
  var usesVerticalBar: Bool {
    if #available(iOS 27.1, *) { return toolbarVerticalEdge != nil }
    return false
  }
  @Entry var colors = palette(dark: false)
}

struct Pixel: View {
  let name: String
  let side: CGFloat
  init(_ name: String, _ side: CGFloat = Tokens.iconMd) {
    self.name = name
    self.side = side
  }

  private static let artwork: [String: String] = {
    let paths = Bundle.main.urls(forResourcesWithExtension: "txt", subdirectory: "icons") ?? []
    return Dictionary(
      uniqueKeysWithValues: paths.compactMap { url in
        guard let grid = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return (url.deletingPathExtension().lastPathComponent, grid)
      })
  }()

  // UIKit menus require an Image to carry the icon across the SwiftUI boundary.
  var image: Image { Image(uiImage: artworkImage) }

  var artworkImage: UIImage {
    let renderer = UIGraphicsImageRenderer(size: CGSize(width: side, height: side))
    let icon = renderer.image { context in
      let unit = side / 7
      let grid =
        name == "share"
        ? (Self.artwork["download"] ?? "").split(separator: "\n").reversed().joined(separator: "\n")
        : Self.artwork[name] ?? ""
      for (y, row) in grid.split(
        separator: "\n", omittingEmptySubsequences: false
      ).enumerated() {
        for (x, cell) in row.enumerated() where cell != " " {
          context.cgContext.setAlpha(cell == "s" ? 0.25 : 1)
          context.fill(
            CGRect(x: CGFloat(x) * unit, y: CGFloat(y) * unit, width: unit, height: unit))
        }
      }
    }
    return icon.withRenderingMode(.alwaysTemplate)
  }

  var body: some View { image.accessibilityHidden(true) }
}

func commandLabel(_ key: TextKey, _ icon: String) -> some View {
  Label {
    Text(text(key: key))
  } icon: {
    Pixel(icon).image
  }
}

extension View {
  @ViewBuilder func preferDocumentActions() -> some View {
    if #available(iOS 27.1, *) {
      toolbarVerticalCompressionBehavior(.prefersToolbarItems)
    } else {
      self
    }
  }
}
