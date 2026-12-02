import CoreGraphics

/// The Rust camera uses the viewport centre as the screen origin for its pan.
struct GraphTransform: Equatable {
  var pan: CGPoint = .zero
  var zoom: CGFloat = 1

  func screen(_ world: CGPoint, in size: CGSize) -> CGPoint {
    CGPoint(
      x: size.width / 2 + pan.x + world.x * zoom,
      y: size.height / 2 + pan.y + world.y * zoom)
  }

  func world(_ screen: CGPoint, in size: CGSize) -> CGPoint {
    CGPoint(
      x: (screen.x - size.width / 2 - pan.x) / zoom,
      y: (screen.y - size.height / 2 - pan.y) / zoom)
  }

  /// Keep the original world anchor underneath the moving midpoint of both fingers.
  static func anchored(
    _ world: CGPoint, at screen: CGPoint, zoom requested: CGFloat, in size: CGSize
  ) -> Self {
    let zoom = min(8, max(0.1, requested))
    return Self(
      pan: CGPoint(
        x: screen.x - size.width / 2 - world.x * zoom,
        y: screen.y - size.height / 2 - world.y * zoom), zoom: zoom)
  }

  static func hitFrame(center: CGPoint, radius: CGFloat) -> CGRect {
    let reach = max(22, radius)
    return CGRect(x: center.x - reach, y: center.y - reach, width: 2 * reach, height: 2 * reach)
  }

  /// A small node gets a finger-sized target. In overlapping targets the closest centre wins.
  static func nearest(to point: CGPoint, count: Int, frameAt: (Int) -> CGRect) -> Int? {
    var nearest: Int?
    var best = CGFloat.infinity
    for i in 0..<count {
      let frame = frameAt(i)
      let distance = hypot(point.x - frame.midX, point.y - frame.midY)
      if distance <= frame.width / 2 && distance < best {
        nearest = i
        best = distance
      }
    }
    return nearest
  }
}

struct GraphLabel {
  enum Priority: Int { case selected, neighbour, other }

  let node: Int
  let frame: CGRect
  let priority: Priority
  let radius: CGFloat

  static func visible(_ candidates: [Self]) -> [Self] {
    let ordered = candidates.sorted { lhs, rhs in
      if lhs.priority != rhs.priority { return lhs.priority.rawValue < rhs.priority.rawValue }
      if lhs.radius != rhs.radius { return lhs.radius > rhs.radius }
      return lhs.node < rhs.node
    }
    var drawn: [Self] = []
    for label in ordered where !drawn.contains(where: { $0.frame.intersects(label.frame) }) {
      drawn.append(label)
    }
    return drawn
  }
}
