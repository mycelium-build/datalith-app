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
  @Entry var square = false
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

  var artworkImage: UIImage { artwork(ink: nil) }

  func artwork(ink: UIColor?) -> UIImage {
    let renderer = UIGraphicsImageRenderer(size: CGSize(width: side, height: side))
    let icon = renderer.image { context in
      ink?.setFill()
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
    return icon.withRenderingMode(ink == nil ? .alwaysTemplate : .alwaysOriginal)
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

extension ThemeVariant {
  var readableColors: Palette {
    var result = colors
    result.textLink = readableLink
    result.textOnAccent = readableOnAccent
    return result
  }
}

private struct ThemedSurface: ViewModifier {
  @Environment(\.colors) private var colors

  func body(content: Content) -> some View {
    content.background(Color(rgba: colors.surface).ignoresSafeArea())
      .foregroundStyle(Color(rgba: colors.text), Color(rgba: colors.textMuted))
      .tint(Color(rgba: colors.text))
      .toolbarBackground(Color(rgba: colors.surfaceBar), for: .navigationBar, .bottomBar)
      .toolbarBackgroundVisibility(.visible, for: .navigationBar, .bottomBar)
  }
}

extension View {
  func themedSurface() -> some View { modifier(ThemedSurface()) }
}

struct DeleteLabel: View {
  @Environment(\.colors) private var colors

  var body: some View {
    Label {
      Text(text(key: .delete)).foregroundStyle(Color(rgba: colors.text))
    } icon: {
      Image(uiImage: Pixel("trash").artwork(ink: UIColor(Color(rgba: colors.danger))))
    }
  }
}
