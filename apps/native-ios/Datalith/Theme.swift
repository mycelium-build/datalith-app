import SwiftUI

extension ThemeVariant {
  // GPUI Component 0.9.1 theme/schema.rs::apply_config and default-theme.json.
  private static let defaults: [String: (UInt32, UInt32)] = [
    "background": (0xffffffff, 0x0a0a0aff),
    "foreground": (0x0a0a0aff, 0xfafafaff),
    "border": (0xe5e5e5ff, 0x262626ff),
    "muted.background": (0xf5f5f5ff, 0x262626ff),
    "primary.background": (0x171717ff, 0xfafafaff),
    "secondary.background": (0xe5e5e5ff, 0x262626ff),
    "base.red": (0xdc2626ff, 0xf87171ff),
    "base.green": (0x16a34aff, 0x4ade80ff),
    "base.yellow": (0xca8a04ff, 0xfacc15ff),
    "base.cyan": (0x0891b2ff, 0x22d3eeff),
    "base.blue": (0x2563ebff, 0x60a5faff),
    "overlay": (0x0000000d, 0x00000033),
  ]

  func pigment(_ key: String) -> UIColor? {
    if let value = colors[key] { return UIColor(rgba: value) }
    if let pair = Self.defaults[key] {
      return UIColor(rgba: mode == .dark ? pair.1 : pair.0)
    }
    switch key {
    case "link", "selection.background", "caret", "button.primary.background": return pigment("primary.background")
    case "accent.background": return pigment("secondary.background")
    case "success.background": return pigment("base.green")
    case "danger.background": return pigment("base.red")
    case "warning.background": return pigment("base.yellow")
    case "info.background": return pigment("base.cyan")
    case "sidebar.accent.background": return pigment("accent.background")
    case "sidebar.border", "input.border": return pigment("border")
    case "primary.foreground", "sidebar.foreground", "popover.foreground": return pigment("foreground")
    case "warning.foreground": return pigment("primary.foreground")
    case "popover.background", "title_bar.background": return pigment("background")
    case "drop_target.background": return pigment("primary.background")?.withAlphaComponent(0.2)
    case "sidebar.background": return blend("background", "border", fraction: 0.15)
    case "muted.foreground": return blend("muted.background", "foreground", fraction: 0.7)
    default: return nil
    }
  }

  private func blend(_ first: String, _ second: String, fraction: CGFloat) -> UIColor? {
    guard let base = pigment(first), let over = pigment(second) else { return nil }
    let a = CIColor(color: base), b = CIColor(color: over)
    let mix = fraction * b.alpha
    func channel(_ x: CGFloat, _ y: CGFloat) -> CGFloat { x * (1 - mix) + y * mix }
    return UIColor(red: channel(a.red, b.red), green: channel(a.green, b.green),
                   blue: channel(a.blue, b.blue), alpha: a.alpha)
  }

  func color(_ key: String) -> Color { Color(uiColor: pigment(key) ?? .clear) }
}

enum Theme {
  static func ui(_ key: String, fallback: UIColor) -> UIColor {
    let library = ThemeLibrary.shared
    let light = library.current(.light).pigment(key) ?? fallback
    let dark = library.current(.dark).pigment(key) ?? fallback
    switch library.preference {
    case .dark: return dark
    case .light: return light
    case .system: return UIColor { $0.userInterfaceStyle == .dark ? dark : light }
    }
  }

  static var success: UIColor { ui("success.background", fallback: .systemGreen) }
  static var warning: UIColor { ui("warning.background", fallback: .systemYellow) }
  static var info: UIColor { ui("info.background", fallback: .systemBlue) }
  static var primary: UIColor { ui("primary.background", fallback: .systemBlue) }
  static var link: UIColor { ui("link", fallback: primary) }
  static var canvas: Color { Color(uiColor: ui("background", fallback: .systemBackground)) }
  static var ink: Color { Color(uiColor: ui("foreground", fallback: .label)) }
  static var mutedSurface: Color { Color(uiColor: ui("muted.background", fallback: .secondarySystemFill)) }
  static var muted: Color { Color(uiColor: ui("muted.foreground", fallback: .secondaryLabel)) }
  static var accent: Color { Color(uiColor: ui("accent.background", fallback: .tintColor)) }
  static var danger: Color { Color(uiColor: ui("danger.background", fallback: .systemRed)) }
  static var sidebarInk: Color { Color(uiColor: ui("sidebar.foreground", fallback: .label)) }
  static var selected: Color {
    let selected = ui("selection.background", fallback: primary)
    return Color(uiColor: UIColor { traits in
      let color = selected.resolvedColor(with: traits)
      return color.withAlphaComponent(min(0.3, color.cgColor.alpha))
    })
  }
  static var sidebar: Color { Color(uiColor: ui("sidebar.background", fallback: .secondarySystemBackground)) }
  static var border: Color { Color(uiColor: ui("border", fallback: .separator)) }
  static var panel: Color { Color(uiColor: ui("popover.background", fallback: .secondarySystemBackground)) }
  /// The side, in points, of a 7×7 pixel icon drawn at about `points` on a screen of `scale`
  /// pixels per point, with text at `textScale` times its default size: the core's `icon_pixels`,
  /// shared with Android's `pixelIconSide`. Bar glyphs pass 1; content icons Dynamic Type's factor.
  static func iconSide(_ points: CGFloat, scale: CGFloat, textScale: CGFloat = 1) -> CGFloat {
    let scale = scale > 0 ? scale : 1
    return CGFloat(
      iconPixels(points: Double(points), scale: Double(scale), textScale: Double(textScale))) / scale
  }

  /// `value` on the pixel grid of a `scale`× screen.
  static func snapped(_ value: CGFloat, scale: CGFloat) -> CGFloat {
    let scale = scale > 0 ? scale : 1
    return (value * scale).rounded() / scale
  }

  // UIKit bar buttons keep their size at every text size, as the system's own do.
  @MainActor static func barGlyph(_ icon: String, flipped: Bool = false) -> UIImage {
    let format = UIGraphicsImageRendererFormat.preferred()
    let side = iconSide(21, scale: format.scale)
    let size = CGSize(width: side, height: side)
    let image = UIGraphicsImageRenderer(size: size, format: format).image { context in
      context.cgContext.interpolationQuality = .none
      UIImage(named: icon)?.draw(in: CGRect(origin: .zero, size: size))
    }
    let glyph = flipped ? image.withHorizontallyFlippedOrientation() : image
    return glyph.withRenderingMode(.alwaysTemplate)
  }

  @MainActor static func barItem(_ icon: String, label: String, id: String,
                                 flipped: Bool = false, action: @escaping () -> Void) -> UIBarButtonItem {
    let item = UIBarButtonItem(image: barGlyph(icon, flipped: flipped),
                               primaryAction: UIAction { _ in action() })
    item.width = 44
    item.accessibilityLabel = label
    item.accessibilityIdentifier = id
    if #available(iOS 26, *) { item.hidesSharedBackground = true }
    return item
  }

  @MainActor static func style(_ bar: UIToolbar, surface: UIColor) {
    let appearance = UIToolbarAppearance()
    appearance.configureWithOpaqueBackground()
    appearance.backgroundColor = surface
    appearance.shadowColor = UIColor(border)
    bar.standardAppearance = appearance
    bar.compactAppearance = appearance
    bar.scrollEdgeAppearance = appearance
    bar.compactScrollEdgeAppearance = appearance
    bar.tintColor = UIColor(ink)
  }

  /// A task's box, `size` points on each side (already at the text size). The check mark is a
  /// pixel icon: snapped to whole pixels per cell and centred on the pixel grid.
  static func checkbox(_ checked: Bool, size: CGFloat, traits: UITraitCollection) -> UIImage {
    let format = UIGraphicsImageRendererFormat.preferred()
    let scale = format.scale
    let size = max(snapped(size, scale: scale), 4)
    return UIGraphicsImageRenderer(size: CGSize(width: size, height: size), format: format).image {
      context in
      let rect = CGRect(x: 1, y: 1, width: size - 2, height: size - 2)
      let box = UIBezierPath(roundedRect: rect, cornerRadius: 3)
      if checked {
        primary.resolvedColor(with: traits).setFill()
        box.fill()
        let mark = UIImage(named: "check")?.withTintColor(
          ui("primary.foreground", fallback: .white).resolvedColor(with: traits),
          renderingMode: .alwaysOriginal)
        let side = iconSide(size - 6, scale: scale)
        let origin = snapped((size - side) / 2, scale: scale)
        context.cgContext.interpolationQuality = .none
        mark?.draw(in: CGRect(x: origin, y: origin, width: side, height: side))
      } else {
        ui("input.border", fallback: ui("border", fallback: .separator)).resolvedColor(with: traits)
          .setStroke()
        box.stroke()
      }
    }
  }
}

private struct PointerHighlight: ViewModifier {
  @State private var hovering = false

  func body(content: Content) -> some View {
    content.background(hovering ? Theme.selected : Color.clear)
      .onHover { hovering = $0 }
  }
}

extension View {
  func pointerHighlight() -> some View { modifier(PointerHighlight()) }
}

/// A pixel icon of Icons.xcassets at about `points` (16 by default), snapped to whole pixels per
/// cell (Theme.iconSide). A content icon follows the text size; a bar glyph passes
/// `followsText: false` and keeps its size, as UIKit bar buttons and Android's bars do.
struct Pixel: View {
  let name: String
  var flip = false
  let points: CGFloat
  let followsText: Bool
  @ScaledMetric private var size: CGFloat
  @Environment(\.displayScale) private var scale
  init(_ name: String, points: CGFloat = 16, flip: Bool = false, followsText: Bool = true) {
    self.name = name
    self.flip = flip
    self.points = points
    self.followsText = followsText
    _size = ScaledMetric(wrappedValue: points, relativeTo: .body)
  }
  var body: some View {
    // Dynamic Type's factor for this nominal size; the core snaps the product (icon_pixels).
    let textScale = followsText && points > 0 ? size / points : 1
    let side = Theme.iconSide(points, scale: scale, textScale: textScale)
    Image(name).renderingMode(.template).resizable().interpolation(.none)
      .frame(width: side, height: side).scaleEffect(x: flip ? -1 : 1)
      .accessibilityHidden(true)
  }
}

/// A bar button (bottom bar, title bar): its glyph keeps a fixed size, as system bar buttons do.
struct IconAction: View {
  @Environment(\.isEnabled) private var enabled
  let icon: String
  let label: String
  let id: String
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      Pixel(icon, followsText: false).foregroundStyle(enabled ? Theme.ink : Color(uiColor: .tertiaryLabel)).frame(
        minWidth: 44, minHeight: 44
      ).contentShape(Rectangle())
    }
    .tint(Theme.ink)
    .pointerHighlight()
    .accessibilityLabel(label).accessibilityIdentifier(id)
  }
}

struct TaskCheckbox: View {
  let checked: Bool
  let size: CGFloat
  @Environment(\.colorScheme) private var scheme
  var body: some View {
    Image(
      uiImage: Theme.checkbox(
        checked, size: size,
        traits: UITraitCollection(
          userInterfaceStyle: scheme == .dark ? .dark : .light))
    ).renderingMode(.original)
  }
}

struct ThemedList<Rows: View>: View {
  @ViewBuilder let rows: Rows
  var body: some View { List { rows.listRowBackground(Theme.panel) } }
}

struct ThemedForm<Rows: View>: View {
  @ViewBuilder let rows: Rows
  var body: some View { Form { rows.listRowBackground(Theme.panel) } }
}
