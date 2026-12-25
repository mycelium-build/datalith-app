import UIKit

enum FormatKey {
  static func pixels(_ rows: [String], side: CGFloat = Tokens.iconMd) -> UIImage {
    let unit = side / 7
    return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { context in
      for (y, row) in rows.enumerated() {
        for (x, cell) in row.enumerated() where cell == "x" {
          context.fill(CGRect(x: CGFloat(x) * unit, y: CGFloat(y) * unit, width: unit, height: unit))
        }
      }
    }.withRenderingMode(.alwaysTemplate)
  }

  static func indent(out: Bool, side: CGFloat = Tokens.iconMd) -> UIImage {
    let arrow = out ? ["  x xxx", " xx", "xxx xxx", " xx", "  x xxx"] :
      ["x   xxx", "xx", "xxx xxx", "xx", "x   xxx"]
    return pixels(["xxxxxxx"] + arrow + ["xxxxxxx"], side: side)
  }
}
