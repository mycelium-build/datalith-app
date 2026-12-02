import SwiftUI

enum ThemeFonts {
  static let available = Set(UIFont.familyNames + ["SF Pro", "New York", "SF Mono", "Pixeloid Sans"])
    .filter { !$0.hasPrefix(".") }.sorted { $0.localizedStandardCompare($1) == .orderedAscending }

  private static func installed(_ name: String?) -> String? {
    guard let name else { return nil }
    if name == ".SystemUIFont" { return "SF Pro" }
    return available.first { $0.caseInsensitiveCompare(name) == .orderedSame }
      ?? UIFont(name: name, size: 17)?.familyName
  }

  static func themeDefault(_ role: FontRole, in variant: ThemeVariant) -> String {
    if let family = installed(variant.fonts[role.rawValue]) { return family }
    switch role {
    case .reading: return themeDefault(.interface, in: variant)
    case .headings: return "Pixeloid Sans"
    case .code: return "Menlo"
    case .interface: return "SF Pro"
    }
  }

  static func font(_ family: String, size: CGFloat) -> UIFont {
    let system = UIFont.systemFont(ofSize: size)
    switch family {
    case "SF Pro": return system
    case "SF Mono": return .monospacedSystemFont(ofSize: size, weight: .regular)
    case "New York":
      return UIFont(descriptor: system.fontDescriptor.withDesign(.serif) ?? system.fontDescriptor, size: size)
    case "Pixeloid Sans": return UIFont(name: "PixeloidSans", size: size) ?? system
    default:
      return UIFont(name: family, size: size)
        ?? UIFont(descriptor: UIFontDescriptor(fontAttributes: [.family: family]), size: size)
    }
  }

  static func scaled(_ family: String, style: UIFont.TextStyle, size: CGFloat? = nil,
                     traits: UITraitCollection? = nil) -> UIFont {
    let base = size ?? UIFont.preferredFont(forTextStyle: style,
      compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)).pointSize
    return UIFontMetrics(forTextStyle: style).scaledFont(for: font(family, size: base), compatibleWith: traits)
  }

  static func ui(_ role: FontRole, _ style: UIFont.TextStyle = .body,
                 traits: UITraitCollection = .current) -> UIFont {
    let library = ThemeLibrary.shared
    let mode = library.preference.resolve(system: traits.userInterfaceStyle == .dark ? .dark : .light)
    return scaled(library.family(role, in: library.current(mode)), style: style, traits: traits)
  }
}

private struct RoleFont: ViewModifier {
  @Environment(\.colorScheme) var scheme
  @Environment(\.dynamicTypeSize) var size
  let role: FontRole
  let style: UIFont.TextStyle
  let baseSize: CGFloat?
  let variant: ThemeVariant?
  let family: String?

  func body(content: Content) -> some View {
    let library = ThemeLibrary.shared
    let selected = variant ?? library.current(library.preference.resolve(system: ThemeMode(scheme)))
    let face = family ?? library.family(role, in: selected)
    let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(size))
    content.font(Font(ThemeFonts.scaled(face, style: style, size: baseSize, traits: traits)))
  }
}

extension EnvironmentValues {
  @Entry var themeRevision: Int = 0
}

extension View {
  func themeFont(_ role: FontRole = .interface, _ style: UIFont.TextStyle = .body,
                 size: CGFloat? = nil, variant: ThemeVariant? = nil, family: String? = nil) -> some View {
    modifier(RoleFont(role: role, style: style, baseSize: size, variant: variant, family: family))
  }

  func themedSheet() -> some View {
    scrollContentBackground(.hidden).presentationBackground(Theme.canvas).appAppearance().vaultToast()
  }

  func themedBars() -> some View {
    toolbarBackground(Theme.canvas, for: .navigationBar, .bottomBar)
      .toolbarBackgroundVisibility(.visible, for: .navigationBar, .bottomBar)
  }

  func appAppearance() -> some View {
    themeFont().foregroundStyle(Theme.ink).tint(Theme.accent)
      .environment(\.themeRevision, ThemeLibrary.shared.revision)
      .background(Theme.canvas.ignoresSafeArea()).preferredColorScheme(ThemeLibrary.shared.colorScheme)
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
