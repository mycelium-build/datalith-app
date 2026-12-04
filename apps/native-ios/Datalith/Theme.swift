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


struct ThemedList<Rows: View>: View {
  @ViewBuilder let rows: Rows
  var body: some View { List { rows.listRowBackground(Theme.panel) } }
}

struct ThemedForm<Rows: View>: View {
  @ViewBuilder let rows: Rows
  var body: some View { Form { rows.listRowBackground(Theme.panel) } }
}
