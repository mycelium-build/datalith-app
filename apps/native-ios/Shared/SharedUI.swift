import SwiftUI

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
