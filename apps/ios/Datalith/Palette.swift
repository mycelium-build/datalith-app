import SwiftUI

extension Color {
  /// A colour of the core's palette, given as 0xRRGGBBAA.
  init(rgba: UInt32) {
    func channel(_ shift: UInt32) -> Double { Double(rgba >> shift & 0xFF) / 255 }
    self.init(.sRGB, red: channel(24), green: channel(16), blue: channel(8), opacity: channel(0))
  }
}

extension EnvironmentValues {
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

  var body: some View {
    Canvas { context, bounds in
      let unit = bounds.width / 7
      for (y, row) in (Self.artwork[name] ?? "").split(
        separator: "\n", omittingEmptySubsequences: false
      ).enumerated() {
        for (x, cell) in row.enumerated() where cell != " " {
          context.opacity = cell == "s" ? 0.25 : 1
          context.fill(
            Path(CGRect(x: CGFloat(x) * unit, y: CGFloat(y) * unit, width: unit, height: unit)),
            with: .foreground)
        }
      }
    }.frame(width: side, height: side).accessibilityHidden(true)
  }
}
