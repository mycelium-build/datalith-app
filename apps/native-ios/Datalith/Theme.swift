import SwiftUI

extension ThemeColors {
  /// A core colour, `0xRRGGBBAA` (`UIColor(rgba:)` is the share extension's too).
  func color(_ rgba: UInt32) -> Color { Color(uiColor: UIColor(rgba: rgba)) }
}

/// The appearance the core resolved (`ThemeView`): its colour tokens, fonts and heading scale. The
/// app forces the core's light or dark appearance, or lets the device's through when the core
/// follows it (System), and reports the device's changes.
enum Theme {
  /// Read on the main thread, by views and UIKit drawing: SwiftUI tracks it as it tracks the store.
  static var view: ThemeView { MainActor.assumeIsolated { Core.shared.store.theme } }
  static var tokens: ThemeColors { view.colors }
  private static func ui(_ rgba: UInt32) -> UIColor { UIColor(rgba: rgba) }

  static var success: UIColor { ui(tokens.success) }
  static var warning: UIColor { ui(tokens.warning) }
  static var info: UIColor { ui(tokens.info) }
  static var primary: UIColor { ui(tokens.primary) }
  static var primaryForeground: UIColor { ui(tokens.primaryForeground) }
  static var link: UIColor { ui(tokens.link) }
  static var caret: UIColor { ui(tokens.caret) }
  static var overlay: UIColor { ui(tokens.overlay) }
  static var inkUI: UIColor { ui(tokens.foreground) }
  static var mutedUI: UIColor { ui(tokens.mutedForeground) }
  static var accentUI: UIColor { ui(tokens.accent) }
  static var borderUI: UIColor { ui(tokens.border) }
  static var inputBorder: UIColor { ui(tokens.input) }
  static var mutedSurfaceUI: UIColor { ui(tokens.muted) }
  static var canvasUI: UIColor { ui(tokens.background) }
  static var canvas: Color { Color(uiColor: canvasUI) }
  static var ink: Color { Color(uiColor: inkUI) }
  static var mutedSurface: Color { Color(uiColor: mutedSurfaceUI) }
  static var muted: Color { Color(uiColor: mutedUI) }
  static var accent: Color { Color(uiColor: accentUI) }
  static var danger: Color { Color(uiColor: ui(tokens.danger)) }
  static var sidebarInk: Color { Color(uiColor: ui(tokens.sidebarForeground)) }
  /// The selection surface: the core clamps its alpha to 0.3, as the desktop does.
  static var selected: Color { Color(uiColor: ui(tokens.selection)) }
  static var sidebar: Color { Color(uiColor: ui(tokens.sidebar)) }
  static var border: Color { Color(uiColor: borderUI) }
  static var panel: Color { Color(uiColor: ui(tokens.popover)) }
  /// The scheme the app forces, or `nil` to let the device's through.
  static var colorScheme: ColorScheme? {
    view.followsSystem ? nil : view.dark ? .dark : .light
  }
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
          primaryForeground.resolvedColor(with: traits),
          renderingMode: .alwaysOriginal)
        let side = iconSide(size - 6, scale: scale)
        let origin = snapped((size - side) / 2, scale: scale)
        context.cgContext.interpolationQuality = .none
        mark?.draw(in: CGRect(x: origin, y: origin, width: side, height: side))
      } else {
        inputBorder.resolvedColor(with: traits)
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
