import SwiftUI

enum Theme {
  private struct Palette: Decodable {
    struct Variant: Decodable {
      let mode: String
      let colors: [String: String]
    }
    let themes: [Variant]
  }
  private static let palettes: [Palette.Variant] = {
    guard let url = Bundle.main.url(forResource: "datalith", withExtension: "json"),
      let data = try? Data(contentsOf: url)
    else { return [] }
    return (try? JSONDecoder().decode(Palette.self, from: data).themes) ?? []
  }()
  static func ui(_ key: String, fallback: UIColor) -> UIColor {
    UIColor { traits in
      let mode = traits.userInterfaceStyle == .dark ? "dark" : "light"
      guard let hex = palettes.first(where: { $0.mode == mode })?.colors[key]?.dropFirst(),
        let value = UInt64(hex, radix: 16)
      else { return fallback.resolvedColor(with: traits) }
      let rgba = hex.count == 6 ? (value << 8) | 255 : value
      func channel(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
      return UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
    }
  }
  static let success = ui("success.background", fallback: ui("base.green", fallback: .systemGreen))
  static let warning = ui(
    "warning.background", fallback: ui("base.yellow", fallback: .systemYellow))
  static let info = ui("info.background", fallback: ui("base.cyan", fallback: .systemBlue))
  static let canvas = Color(uiColor: ui("background", fallback: .systemBackground))
  static let ink = Color(uiColor: ui("foreground", fallback: .label))
  static let mutedSurface = Color(uiColor: ui("muted.background", fallback: .secondarySystemFill))
  static let muted = Color(uiColor: ui("muted.foreground", fallback: .secondaryLabel))
  static let accent = Color(uiColor: ui("accent.background", fallback: .systemBlue))
  // GPUI component theme/schema.rs resolves these missing tokens from the palette.
  static let primary = ui("primary.background", fallback: .systemBlue)
  static let link = ui("link", fallback: primary)
  static let danger = Color(
    uiColor: ui("danger.background", fallback: ui("base.red", fallback: .systemRed)))
  static let sidebarInk = Color(
    uiColor: ui("sidebar.foreground", fallback: ui("foreground", fallback: .label)))
  static let selected = Color(
    uiColor: UIColor { traits in
      let color = ui("selection.background", fallback: primary).resolvedColor(with: traits)
      return color.withAlphaComponent(min(0.3, color.cgColor.alpha))
    })
  static let sidebar = Color(
    uiColor: ui(
      "sidebar.background",
      fallback: UIColor { traits in
        let base = CIColor(
          color: ui("background", fallback: .systemBackground).resolvedColor(with: traits))
        let edge = CIColor(color: ui("border", fallback: .separator).resolvedColor(with: traits))
        func blend(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a * 0.85 + b * 0.15 }
        return UIColor(
          red: blend(base.red, edge.red), green: blend(base.green, edge.green),
          blue: blend(base.blue, edge.blue), alpha: 1)
      }))
  static let border = Color(uiColor: ui("border", fallback: .separator))
  static let panel = Color(uiColor: ui("popover.background", fallback: .secondarySystemBackground))
  static let pixel = Font.custom("PixeloidSans", size: 20, relativeTo: .headline)
  static func checkbox(_ checked: Bool, size: CGFloat, traits: UITraitCollection) -> UIImage {
    UIGraphicsImageRenderer(size: CGSize(width: size, height: size)).image { _ in
      let rect = CGRect(x: 1, y: 1, width: size - 2, height: size - 2)
      let box = UIBezierPath(roundedRect: rect, cornerRadius: 3)
      if checked {
        primary.resolvedColor(with: traits).setFill()
        box.fill()
        let mark = UIImage(named: "check")?.withTintColor(
          ui("primary.foreground", fallback: .white).resolvedColor(with: traits),
          renderingMode: .alwaysOriginal)
        mark?.draw(in: rect.insetBy(dx: 2, dy: 2))
      } else {
        ui("input", fallback: ui("border", fallback: .separator)).resolvedColor(with: traits)
          .setStroke()
        box.stroke()
      }
    }
  }
}

struct Pixel: View {
  let name: String
  var flip = false
  @ScaledMetric(relativeTo: .body) private var size: CGFloat = 17
  init(_ name: String, flip: Bool = false) {
    self.name = name
    self.flip = flip
  }
  var body: some View {
    Image(name).renderingMode(.template).resizable().interpolation(.none)
      .frame(width: size, height: size).scaleEffect(x: flip ? -1 : 1)
      .accessibilityHidden(true)
  }
}

struct IconAction: View {
  @Environment(\.isEnabled) private var enabled
  let icon: String
  let label: String
  let id: String
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      Pixel(icon).foregroundStyle(enabled ? Theme.ink : Theme.muted.opacity(0.55)).frame(
        minWidth: 44, minHeight: 44
      ).contentShape(Rectangle())
    }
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
