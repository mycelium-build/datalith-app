import UIKit
import simd

struct GraphFade {
  private var from: Float = 0
  private var start: Double = 0
  private(set) var target: Float = 0

  mutating func set(_ visible: Bool, at now: Double, reduced: Bool) {
    let next: Float = visible ? 1 : 0
    guard next != target || reduced else { return }
    from = reduced ? next : value(at: now)
    start = now
    target = next
  }

  func value(at now: Double) -> Float {
    from + (target - from) * Float(min(1, max(0, (now - start) / 0.15)))
  }
}

private final class GraphLabel: UILabel {
  // Cut the native text layer around dots. They stay in the single Metal point pass.
  func revealDots(_ points: [GraphPoint], _ radii: [Float]) {
    let path = CGMutablePath()
    let x = Float(frame.midX), y = Float(frame.midY)
    let w = Float(frame.width / 2), h = Float(frame.height / 2)
    for i in points.indices {
      let r = radii[i] + 0.4
      let dx = points[i].x - x, dy = points[i].y - y
      if abs(dx) > w + r || abs(dy) > h + r { continue }
      path.addEllipse(in: CGRect(x: CGFloat(dx + w - r), y: CGFloat(dy + h - r),
        width: CGFloat(2 * r), height: CGFloat(2 * r)))
    }
    guard !path.isEmpty else { layer.mask = nil; return }
    let mask = layer.mask as? CAShapeLayer ?? CAShapeLayer()
    path.addRect(bounds)
    mask.fillRule = .evenOdd
    mask.frame = bounds
    mask.path = path
    layer.mask = mask
  }

  override func drawText(in rect: CGRect) {
    guard let context = UIGraphicsGetCurrentContext() else { return }
    context.saveGState()
    context.setLineJoin(.round)
    let outline: [NSAttributedString.Key: Any] = [
      .font: font as Any, .strokeColor: UIColor(Colors.surface), .strokeWidth: 240 / font.pointSize,
    ]
    if let text {
      let size = (text as NSString).size(withAttributes: outline)
      let origin = CGPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2)
      (text as NSString).draw(at: origin, withAttributes: outline)
    }
    context.restoreGState()
    super.drawText(in: rect)
  }
}

@MainActor final class GraphNames {
  private struct Name {
    let label: GraphLabel
    var fade = GraphFade()
  }
  let overlay = UIView()
  private let model: GraphModel
  private let priority: [Int]
  private let degree: [Int]
  private var names: [Int: Name] = [:]
  private var sizes: [Int: CGSize] = [:]
  private var font = UIFont.preferredFont(forTextStyle: .caption1)
  private var chosen = Set<Int>()
  private var nextLayout: Double = 0
  private var dense = false
  private var held: UInt32?
  private var frozen = false
  private var resting = false
  var legend = CGRect.zero { didSet { if legend != oldValue { resting = false } } }
  var area = CGRect.zero { didSet { if area != oldValue { resting = false } } }

  init(_ graph: GraphEngine) {
    model = graph.model
    degree = graph.degree
    priority = graph.priority
    overlay.isUserInteractionEnabled = false
    reset()
  }

  func reset() {
    font = UIFontMetrics(forTextStyle: .caption1).scaledFont(for:
      UIFont(name: FontFamily.ibmPlexSans.postScriptName(weight: 400), size: 13) ?? .preferredFont(forTextStyle: .caption1))
    sizes.removeAll(keepingCapacity: true)
    for name in names.values { name.label.removeFromSuperview() }
    names.removeAll()
    nextLayout = 0
    frozen = false
    resting = false
  }

  private func box(_ index: Int, _ p: GraphPoint, _ radius: Float) -> CGRect {
    let size = sizes[index] ?? (model.nodes[index].label as NSString).size(withAttributes: [.font: font])
    sizes[index] = size
    let width = ceil(size.width) + 4
    return CGRect(x: CGFloat(p.x) - width / 2, y: CGFloat(p.y + radius) + 1, width: width, height: ceil(size.height) + 4)
  }

  private func makeName(_ i: Int) -> Name {
    let label = GraphLabel()
    label.text = model.nodes[i].label
    label.font = font
    label.textColor = UIColor(model.nodes[i].orphan ? Colors.textMuted : Colors.text)
    label.textAlignment = .center
    overlay.addSubview(label)
    return Name(label: label)
  }

  func fit(_ positions: [GraphPoint], indices: [Int], style: GraphStyle) -> GraphViewpoint {
    var view = GraphViewpoint.fit(positions, indices: indices, in: area)
    guard !indices.isEmpty else { return view }
    let frame = area.insetBy(dx: 16, dy: 16)
    let scale = sqrt(view.zoom)
    var content = CGRect.null
    for i in indices {
      let point = view.screen(positions[i]), radius = style.dots[i].radius(scale, focus: 0)
      let dot = CGRect(origin: CGPoint(point), size: .zero).insetBy(dx: -CGFloat(radius), dy: -CGFloat(radius))
      content = content.union(dot)
      if chosen.contains(i), names[i]?.label.alpha ?? 0 > 0 { content = content.union(box(i, point, radius)) }
    }
    let factor = Float(min(1, frame.width / max(1, content.width), frame.height / max(1, content.height)))
    if factor <= 0 { return view }
    view.zoom *= factor
    view.center = GraphPoint(Float(frame.midX), Float(frame.midY)) +
      (view.center - GraphPoint(Float(content.midX), Float(content.midY))) * factor
    return view
  }

  private func ordered(_ visible: [Int], _ light: GraphLight) -> [Int] {
    var result = light.focus.map { [Int($0)] } ?? []
    result += visible.filter { light.neighbours.contains($0) }
    if dense { return result + visible }
    let previous = chosen
    return result + visible.sorted { a, b in
      if degree[a] != degree[b] { return degree[a] > degree[b] }
      return previous.contains(a) && !previous.contains(b)
    }
  }

  private func choose(_ points: [GraphPoint], _ radii: [Float], _ light: GraphLight) -> Set<Int> {
    let visible = priority.filter { area.contains(CGPoint(points[$0])) }
    let coverage = CGFloat(visible.count) * 1700 / max(1, area.width * area.height)
    dense = coverage > (dense ? 0.85 : 1.15)
    let candidates = ordered(visible, light)
    let leading = Set(visible.prefix(10).filter { degree[$0] > 0 })
    func disc(_ i: Int) -> CGRect {
      let r = CGFloat(radii[i]), p = CGPoint(points[i])
      return CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r)
    }
    let discs = dense ? [] : visible.map(disc)
    let neighbours = light.neighbours.map(disc) + (light.focus.map { [disc(Int($0))] } ?? [])
    let viewport = area.insetBy(dx: 16, dy: 16)
    var occupied = [legend]
    var selected = Set<Int>()
    for i in candidates {
      let focus = light.focus == UInt32(i) || light.neighbours.contains(i)
      if focus {
        if selected.count >= 13 { continue }
      } else if selected.count >= (dense ? 6 : 80) { break }
      if selected.contains(i) { continue }
      let rect = box(i, points[i], radii[i])
      let padding: CGFloat = chosen.contains(i) ? 0.25 : 1.5
      guard viewport.contains(rect), !occupied.contains(where: { $0.intersects(rect) }),
        permits(rect, prominent: leading.contains(i), obstacles: focus ? neighbours : discs,
                focused: focus, held: light.focus == UInt32(i)) else { continue }
      occupied.append(rect.insetBy(dx: -padding, dy: -padding))
      selected.insert(i)
    }
    return selected
  }

  private func permits(_ box: CGRect, prominent: Bool, obstacles: [CGRect], focused: Bool, held: Bool) -> Bool {
    if held || (prominent && !focused && box.width < area.width / 3) { return true }
    return !obstacles.contains { $0.intersects(box) }
  }

  func cameraChanged() { resting = false }

  private func needsLayout(_ now: Double, held: UInt32?, moving: Bool, freeze: Bool) -> Bool {
    defer { self.held = held; frozen = freeze; resting = !moving }
    if self.held != held { return true }
    if held != nil { return false }
    if !moving { return !resting }
    if freeze { return !frozen }
    return now >= nextLayout
  }

  func update(_ points: [GraphPoint], _ radii: [Float], _ light: GraphLight,
              at now: Double, held: UInt32?, reduced: Bool, moving: Bool, freeze: Bool, opening: Float) -> Bool {
    if needsLayout(now, held: held, moving: moving, freeze: freeze) {
      chosen = choose(points, radii, light)
      nextLayout = now + 0.1
    }
    var animating = false
    for i in chosen.union(names.keys) {
      var name = names[i] ?? makeName(i)
      let rect = box(i, points[i], radii[i])
      let inside = area.contains(rect) && !legend.intersects(rect)
      let visible = inside && chosen.contains(i)
      name.fade.set(visible, at: now, reduced: reduced)
      let alpha = name.fade.value(at: now)
      if alpha == 0 && !visible {
        name.label.removeFromSuperview()
        names.removeValue(forKey: i)
        continue
      }
      name.label.frame = rect
      if !dense && light.focus == nil { name.label.revealDots(points, radii) }
      else { name.label.layer.mask = nil }
      name.label.alpha = inside ? CGFloat(alpha * opening * light.value(light.nodes[i]).x) : 0
      names[i] = name
      if alpha != name.fade.target { animating = true }
    }
    return animating
  }
}
