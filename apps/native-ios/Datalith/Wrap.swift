import SwiftUI

// Lay chips out at their natural width, wrapping both rows and long individual tokens.
struct TodoWrap: Layout {
  var spacing: CGFloat = 5
  func placement(_ width: CGFloat, _ subviews: Subviews) -> ([CGRect], CGSize) {
    var boxes: [CGRect] = []
    var x: CGFloat = 0
    var y: CGFloat = 0
    var height: CGFloat = 0
    var used: CGFloat = 0
    for view in subviews {
      let natural = view.sizeThatFits(.unspecified)
      let size = view.sizeThatFits(ProposedViewSize(width: min(natural.width, width), height: nil))
      if x > 0 && x + size.width > width {
        x = 0
        y += height + spacing
        height = 0
      }
      boxes.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
      used = max(used, x + size.width)
      x += size.width + spacing
      height = max(height, size.height)
    }
    return (boxes, CGSize(width: used, height: y + height))
  }
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    placement(proposal.width ?? .greatestFiniteMagnitude, subviews).1
  }
  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    for (view, rect) in zip(subviews, placement(bounds.width + 0.01, subviews).0) {
      view.place(
        at: CGPoint(x: bounds.minX + rect.minX, y: bounds.minY + rect.minY),
        proposal: ProposedViewSize(rect.size))
    }
  }
}
