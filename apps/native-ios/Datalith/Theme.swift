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
  static let success = ui("success", fallback: ui("base.green", fallback: .systemGreen))
  static let warning = ui("warning", fallback: ui("base.yellow", fallback: .systemYellow))
  static let info = ui("info", fallback: ui("base.blue", fallback: .systemBlue))
  static let canvas = Color(uiColor: ui("background", fallback: .systemBackground))
  static let ink = Color(uiColor: ui("foreground", fallback: .label))
  static let muted = Color(uiColor: ui("muted.foreground", fallback: .secondaryLabel))
  static let accent = Color(uiColor: ui("accent.background", fallback: .systemBlue))
  static let selected = Color(
    uiColor: ui(
      "selection.background", fallback: ui("list.active.background", fallback: .secondarySystemFill)
    ))
  static let sidebar = Color(
    uiColor: ui(
      "sidebar.background", fallback: ui("popover.background", fallback: .secondarySystemBackground)
    ))
  static let border = Color(uiColor: ui("border", fallback: .separator))
  static let panel = Color(uiColor: ui("popover.background", fallback: .secondarySystemBackground))
  static let pixel = Font.custom("PixeloidSans", size: 20, relativeTo: .headline)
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
