import SwiftUI

/// A pixel icon in the current text colour. It grows by one step at the accessibility text sizes.
///
/// VoiceOver skips it: an icon alone in a button needs an `accessibilityLabel` on the button.
struct PixelIcon: View {
  let icon: Icon
  let size: CGFloat
  @Environment(\.dynamicTypeSize) private var textSize

  init(_ icon: Icon, size: CGFloat = Tokens.iconMd) {
    self.icon = icon
    self.size = size
  }

  var body: some View {
    icon.image(size: textSize.isAccessibilitySize ? size + 7 : size).accessibilityHidden(true)
  }
}

extension Icon {
  /// The icon as an image, for the menus and bars that only accept one. `size` is a multiple of 7.
  func image(size: CGFloat = Tokens.iconMd, ink: UIColor? = nil) -> Image {
    let pixel = size / 7
    let bounds = CGSize(width: size, height: size)
    let drawing = UIGraphicsImageRenderer(size: bounds).image { context in
      for (y, row) in rows.enumerated() {
        for (x, cell) in row.enumerated() where cell != " " {
          (ink ?? .black).withAlphaComponent(cell == "s" ? 0.25 : 1).setFill()
          context.fill(
            CGRect(x: CGFloat(x) * pixel, y: CGFloat(y) * pixel, width: pixel, height: pixel))
        }
      }
    }
    return Image(uiImage: drawing.withRenderingMode(ink == nil ? .alwaysTemplate : .alwaysOriginal)).interpolation(.none)
  }
}
