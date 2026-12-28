import SwiftUI

/// A text style of the design system. The generated `TypeStyle+Tokens.swift` lists them all.
struct TypeStyle {
  let family: FontFamily
  let size: CGFloat
  let weight: Int
  /// Line height, as a multiple of the size.
  let leading: CGFloat
  let relativeTo: UIFont.TextStyle

  /// The size that goes with the system text size.
  func points(at textSize: DynamicTypeSize) -> CGFloat {
    let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(textSize))
    let scaled = UIFontMetrics(forTextStyle: relativeTo).scaledValue(for: size, compatibleWith: traits)
    if FontFamily.serifs.contains(family), size == 27 || size == 18 {
      let body = UIFontMetrics(forTextStyle: .body).scaledValue(for: 17, compatibleWith: traits)
      return max(body, min(size + body - 17, size + 27))
    }
    guard family == .pixeloidSans else { return scaled }

    // Pixeloid stays on its grid of 9 pixels. It gains what the body gains, never falls under the
    // body, and grows by three steps at most.
    let body = UIFontMetrics(forTextStyle: .body).scaledValue(for: 17, compatibleWith: traits)
    let grown = ((size + body - 17) / 9).rounded() * 9
    return max(min(max(grown, size), size + 27), (body / 9).rounded(.up) * 9)
  }

  func font(at textSize: DynamicTypeSize, bold: Bool = false, italic: Bool = false) -> Font {
    Font(uiFont(at: textSize, bold: bold, italic: italic))
  }

  func uiFont(at textSize: DynamicTypeSize, bold: Bool = false, italic: Bool = false) -> UIFont {
    let points = points(at: textSize)
    let name = family.postScriptName(weight: bold ? 700 : weight)
    var descriptor = UIFontDescriptor(name: name, size: points)
    if FontFamily.codeFonts.contains(family) {
      // Code shows exactly the characters of the file, so its ligatures are off.
      let off = [
        [UIFontDescriptor.FeatureKey.type: kLigaturesType, .selector: kCommonLigaturesOffSelector],
        [.type: kContextualAlternatesType, .selector: kContextualAlternatesOffSelector],
      ]
      descriptor = descriptor.addingAttributes([.featureSettings: off])
    }
    if italic {
      // The design system has no italic files: the upright letters are slanted by 12 degrees.
      let slant = CGAffineTransform(a: 1, b: 0, c: tan(.pi / 15), d: 1, tx: 0, ty: 0)
      descriptor = descriptor.withMatrix(slant)
    }
    return UIFont(descriptor: descriptor, size: points)
  }
}

extension FontFamily {
  /// The file of this weight, or the closest one the family has.
  func postScriptName(weight: Int) -> String {
    let faces = Self.faces[self] ?? [:]
    return faces.min { abs($0.key - weight) < abs($1.key - weight) }?.value ?? rawValue
  }
}

extension View {
  /// Sets the font and line height of a design system style. It follows the system text size.
  func textStyle(_ style: TypeStyle) -> some View { modifier(TextStyleModifier(style: style)) }
}

private struct TextStyleModifier: ViewModifier {
  let style: TypeStyle
  @Environment(\.dynamicTypeSize) private var textSize

  func body(content: Content) -> some View {
    content
      .font(style.font(at: textSize))
      .lineHeight(.exact(points: (style.points(at: textSize) * style.leading).rounded()))
  }
}
