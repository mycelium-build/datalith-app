import SwiftUI

/// The text a font family applies to: `ThemeView.fonts`.
enum FontRole {
  case interface, reading, headings, code
}

/// The core's families (`ThemeView.fonts`, §11: the same five on both platforms) as UIKit draws
/// them, at the system text size.
enum ThemeFonts {
  static func face(_ role: FontRole) -> FontFace {
    let fonts = Theme.view.fonts
    switch role {
    case .interface: return fonts.interface
    case .reading: return fonts.reading
    case .headings: return fonts.headings
    case .code: return fonts.code
    }
  }

  static func font(_ face: FontFace, size: CGFloat) -> UIFont {
    let system = UIFont.systemFont(ofSize: size)
    switch face {
    case .sans: return system
    case .mono: return .monospacedSystemFont(ofSize: size, weight: .regular)
    case .serif:
      return UIFont(descriptor: system.fontDescriptor.withDesign(.serif) ?? system.fontDescriptor, size: size)
    case .pixeloid: return UIFont(name: pixelFontName(), size: size) ?? system
    }
  }

  static func scaled(_ face: FontFace, style: UIFont.TextStyle, size: CGFloat? = nil,
                     traits: UITraitCollection? = nil) -> UIFont {
    let base = size ?? UIFont.preferredFont(forTextStyle: style,
      compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)).pointSize
    return UIFontMetrics(forTextStyle: style).scaledFont(for: font(face, size: base), compatibleWith: traits)
  }

  /// The font of `role` at `style`; `percent` scales its default size (a heading's level, from
  /// `ThemeView.headingScale`).
  static func ui(_ role: FontRole, _ style: UIFont.TextStyle = .body, percent: UInt16 = 100,
                            traits: UITraitCollection = .current) -> UIFont {
    let base = UIFont.preferredFont(forTextStyle: style,
      compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)).pointSize
    return scaled(face(role), style: style, size: base * CGFloat(percent) / 100, traits: traits)
  }

  /// A heading of `level` (1 to 6): the theme's scale over the body size, in per cent.
  static func headingPercent(_ level: Int) -> UInt16 {
    let scale = Theme.view.headingScale
    return scale.indices.contains(level - 1) ? scale[level - 1] : 100
  }
}

private struct RoleFont: ViewModifier {
  @Environment(\.dynamicTypeSize) var size
  let role: FontRole
  let style: UIFont.TextStyle
  let baseSize: CGFloat?
  let face: FontFace?

  func body(content: Content) -> some View {
    let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(size))
    content.font(Font(ThemeFonts.scaled(face ?? ThemeFonts.face(role), style: style, size: baseSize, traits: traits)))
  }
}

extension EnvironmentValues {
  @Entry var themeRevision: Int = 0
}

extension View {
  func themeFont(_ role: FontRole = .interface, _ style: UIFont.TextStyle = .body,
                 size: CGFloat? = nil, face: FontFace? = nil) -> some View {
    modifier(RoleFont(role: role, style: style, baseSize: size, face: face))
  }

  func themedSheet() -> some View {
    scrollContentBackground(.hidden).presentationBackground(Theme.canvas).appAppearance()
  }

  func themedBars() -> some View {
    toolbarBackground(Theme.canvas, for: .navigationBar, .bottomBar)
      .toolbarBackgroundVisibility(.visible, for: .navigationBar, .bottomBar)
  }

  /// The core's appearance: its fonts and colours, and the scheme it forces (none under System).
  func appAppearance() -> some View {
    themeFont().foregroundStyle(Theme.ink).tint(Theme.accent)
      .environment(\.themeRevision, Theme.view.hashValue)
      .background(Theme.canvas.ignoresSafeArea()).preferredColorScheme(Theme.colorScheme)
  }
}

@MainActor
func themedSection<Rows: View>(_ title: String, @ViewBuilder rows: () -> Rows) -> some View {
  Section {
    rows()
  } header: {
    Text(title).themeFont(.headings, .footnote).foregroundStyle(Theme.muted)
  }
}

extension UIFont {
  func withTraits(_ traits: UIFontDescriptor.SymbolicTraits) -> UIFont {
    guard
      let descriptor = fontDescriptor.withSymbolicTraits(
        fontDescriptor.symbolicTraits.union(traits))
    else { return self }
    return UIFont(descriptor: descriptor, size: 0)
  }
}
