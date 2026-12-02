import SwiftUI

/// The extension needs the selected colors even when the host app is suspended.
struct ShareBarTheme: Codable {
  static let key = "shareBarTheme"
  static let store = UserDefaults(suiteName: SharedVaults.group)
  static let defaults = Self(light: 0xf9f9f9ff, dark: 0x131313ff, preference: "system")

  let light: UInt32
  let dark: UInt32
  let preference: String

  var scheme: ColorScheme? {
    switch preference { case "dark": .dark; case "light": .light; default: nil }
  }

  func publish() { Self.store?.set(try? JSONEncoder().encode(self), forKey: Self.key) }
}

extension UIColor {
  convenience init(rgba: UInt32) {
    func channel(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
    self.init(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
  }
}

extension ToolbarContent {
  @ToolbarContentBuilder
  func withoutSystemBarMaterial() -> some ToolbarContent {
    if #available(iOS 26, *) { sharedBackgroundVisibility(.hidden) }
    else { self }
  }
}
