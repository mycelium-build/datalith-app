import SwiftUI
import simd

struct GraphInput: UIViewRepresentable {
  let graph: GraphEngine
  let fit: Int
  let finding: Bool
  let legend: CGSize
  let destination: UInt32?
  let selection: GraphSelection
  let select: (GraphSelection) -> Void
  let open: (String) -> Void

  func makeUIView(context: Context) -> GraphSurface { GraphSurface(graph: graph) }
  func updateUIView(_ view: GraphSurface, context: Context) {
    let dark = context.environment.colorScheme == .dark
    view.update(self, reduced: context.environment.accessibilityReduceMotion, theme: Preferences.shared.theme(dark))
  }
  static func dismantleUIView(_ view: GraphSurface, coordinator: ()) { view.stop() }
}

final class GraphSurface: UIView {
  private let graph: GraphEngine
  private var metal: GraphMetal?
  private let names: GraphNames
  private let all: [Int]
  private let linked: [Int]
  private var model: GraphModel { graph.model }
  private var positions: [GraphPoint] = []
  private var points: [GraphPoint]
  private var radii: [Float]
  private var motion = GraphMotion()
  private var camera: GraphViewpoint { motion.camera }
  private var frameAt = 0
  private var lastArea = CGRect.zero
  private var fitID = 0
  private var destination: UInt32?
  private var input: GraphInput?
  private var light: GraphLight
  private var style: GraphStyle
  private var theme: ThemeChoice?
  private var display: CADisplayLink?
  private var held: UInt32?
  private var pinned = GraphPoint.zero
  private var offset = GraphPoint.zero
  private var anchor = GraphPoint.zero
  private var origin = GraphPoint.zero
  private var pinchSpeed: (velocity: Float, time: Double) = (0, 0)
  private var reduced = false
  private var start: Double?
  private var opening: Float = 0
  private var density: Float { style.density(model.edges.count, zoom: camera.zoom) }

  init(graph: GraphEngine) {
    self.graph = graph
    let model = graph.model
    all = Array(model.nodes.indices)
    linked = model.nodes.indices.filter { !model.nodes[$0].orphan }
    light = GraphLight(model)
    style = GraphStyle(graph, .current)
    names = GraphNames(graph)
    points = Array(repeating: .zero, count: model.nodes.count)
    radii = Array(repeating: 0, count: model.nodes.count)
    super.init(frame: .zero)
    isOpaque = false
    clipsToBounds = true
    GraphMetal.prepare { [weak self] in self?.installMetal() }
    addSubview(names.overlay)
    let pan = UIPanGestureRecognizer(target: self, action: #selector(drag))
    pan.maximumNumberOfTouches = 1
    addGestureRecognizer(pan)
    addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap)))
    addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinch)))
    let hold = UILongPressGestureRecognizer(target: self, action: #selector(drag))
    hold.minimumPressDuration = 0.42
    addGestureRecognizer(hold)
    registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitPreferredContentSizeCategory.self]) {
      (view: GraphSurface, _: UITraitCollection) in view.refreshStyle()
    }
  }

  required init?(coder: NSCoder) { nil }

  private func installMetal() {
    guard let surface = GraphMetal(model) else { return }
    metal = surface
    layer.insertSublayer(surface.layer, at: 0)
    surface.style(style)
    surface.light(light)
    setNeedsDisplay()
    setNeedsLayout()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard let window else { stop(); return }
    graph.show(reduced: reduced)
    if display == nil {
      let link = CADisplayLink(target: self, selector: #selector(tick))
      let rate = Float(window.windowScene?.screen.maximumFramesPerSecond ?? 60)
      link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: rate, preferred: rate)
      link.add(to: .main, forMode: .common)
      display = link
    }
    refreshStyle()
  }

  func stop() {
    graph.hide()
    held = nil
    display?.invalidate()
    display = nil
  }

  private func refreshStyle() {
    style = GraphStyle(graph, traitCollection)
    metal?.style(style)
    names.reset()
    display?.isPaused = false
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    names.overlay.frame = bounds
    if let surface = metal?.layer {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      surface.frame = bounds
      surface.contentsScale = traitCollection.displayScale
      surface.drawableSize = CGSize(width: bounds.width * surface.contentsScale, height: bounds.height * surface.contentsScale)
      CATransaction.commit()
    }
    display?.isPaused = false
  }

  fileprivate func update(_ input: GraphInput, reduced: Bool, theme: ThemeChoice?) {
    if self.input == nil { fitID = input.fit }
    self.input = input
    if self.theme != theme { self.theme = theme; refreshStyle() }
    if self.reduced != reduced {
      self.reduced = reduced
      if window != nil { graph.show(reduced: reduced) }
    }
    names.legend = input.finding ? .zero : CGRect(origin: .zero, size: input.legend)
    updateLight()
    display?.isPaused = false
  }

  private func updateLight() {
    let choice = held.map(GraphSelection.node) ?? input?.selection ?? .all
    if light.fade(to: choice, model: model) { metal?.light(light) }
  }

  private func fit(_ includeAll: Bool) -> GraphViewpoint {
    let full = names.fit(positions, indices: all, style: style)
    guard !includeAll, !linked.isEmpty, linked.count < all.count else { return full }
    let connected = names.fit(positions, indices: linked, style: style)
    return connected.opening(includingAll: full)
  }

  private func updateCamera(_ step: GraphStep, first: Bool) {
    var area = bounds.inset(by: safeAreaInsets)
    if input?.finding == true { area.size.height = max(1, area.height - 116) }
    motion.resize(from: lastArea, to: area)
    names.area = area
    defer { lastArea = area }
    if let input, fitID != input.fit {
      fitID = input.fit
      destination = nil
      names.cameraChanged()
      motion.fly(to: fit(true), fit: true, reduced: reduced)
    } else if destination != input?.destination {
      destination = input?.destination
      guard let destination else { return }
      let scale = fit(true).zoom * 2
      let middle = GraphPoint(Float(area.midX), Float(area.midY))
      let target = GraphViewpoint(zoom: scale, center: middle - positions[Int(destination)] * scale)
      motion.fly(to: target, reduced: reduced)
    } else if motion.fitting && (first || area != lastArea || step.number >= frameAt || (step.settled && frameAt != .max)) {
      motion.frame(fit(motion.includeAll), immediate: reduced || first || area != lastArea)
      frameAt = step.settled ? .max : step.number + 12
    }
  }

  private var freezeNames: Bool { motion.fitting && opening >= 1 }

  @objc private func tick() {
    guard !bounds.isEmpty, let step = graph.latest else { return }
    if reduced && !step.settled && held == nil { return }
    let time = CACurrentMediaTime()
    let first = start == nil
    if first { start = time }
    opening = reduced ? 1 : min(1, Float((time - (start ?? time) + 1 / 60) / 0.4))
    step.sample(at: time, into: &positions)
    if let held { positions[Int(held)] = pinned }
    updateCamera(step, first: first)
    motion.advance(time, reduced: reduced)
    light.advance(time, reduced: reduced)
    let moving = held != nil || !step.settled || motion.moving || opening < 1 || light.fraction < 1
    let drawn = drawGraph()
    let fading = names.update(points, radii, light, at: time, held: held, reduced: reduced,
      moving: moving, freeze: freezeNames, opening: opening)
    display?.isPaused = drawn && !moving && !fading
  }

  private func drawGraph() -> Bool {
    let scale = sqrt(camera.zoom)
    let camera = self.camera
    for i in positions.indices {
      points[i] = camera.screen(positions[i])
      radii[i] = style.dots[i].radius(scale, focus: light.value(light.nodes[i]).y)
    }
    guard let metal else { setNeedsDisplay(); return true }
    return metal.draw(positions, camera: camera, style: style, opening: opening, light: light, density: density)
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    if !positions.isEmpty { motion.stop(keepFraming: true) }
    super.touchesBegan(touches, with: event)
  }

  private func hit(_ point: GraphPoint) -> UInt32? {
    var best: UInt32?
    var nearest = Float.infinity
    for i in positions.indices {
      let distance = simd_distance(points[i], point)
      if distance <= max(Float(Tokens.rowIos / 2), radii[i]) && distance < nearest {
        nearest = distance
        best = UInt32(i)
      }
    }
    return best
  }

  @objc private func tap(_ gesture: UITapGestureRecognizer) {
    if let index = hit(gesture.location(in: self).graphPoint) { input?.open(model.nodes[Int(index)].path) }
    else { input?.select(.all) }
  }

  @objc private func pinch(_ gesture: UIPinchGestureRecognizer) {
    guard !positions.isEmpty else { return }
    names.cameraChanged()
    switch gesture.state {
    case .began, .changed:
      motion.stop()
      anchor = gesture.location(in: self).graphPoint
      if gesture.state == .began { origin = camera.world(anchor) }
      motion.camera = camera.anchored(at: anchor, world: origin, factor: Float(gesture.scale))
      pinchSpeed = (Float(gesture.velocity), CACurrentMediaTime())
      gesture.scale = 1
    case .ended where !reduced && CACurrentMediaTime() - pinchSpeed.time < 0.08:
      let factor = exp(min(0.18, max(-0.18, pinchSpeed.velocity * 0.05)))
      motion.fly(to: camera.anchored(at: anchor, world: origin, factor: factor), duration: 0.24, reduced: false)
    default: break
    }
    display?.isPaused = false
  }

  @objc private func drag(_ gesture: UIGestureRecognizer) {
    guard !positions.isEmpty else { return }
    let point = gesture.location(in: self).graphPoint
    let pan = gesture as? UIPanGestureRecognizer
    if gesture.state == .began {
      motion.stop()
      let start = point - (pan?.translation(in: self).graphPoint ?? .zero)
      held = hit(start)
      if let held {
        Feedback.lift()
        offset = points[Int(held)] - start
        if pan == nil { input?.select(.node(held)) }
        updateLight()
      }
    }
    if gesture.state == .ended || gesture.state == .cancelled {
      if held != nil {
        held = nil
        graph.release()
        updateLight()
      } else if let pan, gesture.state == .ended, !reduced {
        motion.velocity = pan.velocity(in: self).graphPoint / 60
      }
    } else if let held {
      pinned = camera.world(point + offset)
      graph.move(held, to: pinned)
    } else if let pan {
      names.cameraChanged()
      motion.camera.center += pan.translation(in: self).graphPoint
      pan.setTranslation(.zero, in: self)
    }
    display?.isPaused = false
  }

  // A device without a Metal pipeline keeps the same camera, labels and gestures.
  override func draw(_ rect: CGRect) {
    guard metal == nil, !positions.isEmpty, let context = UIGraphicsGetCurrentContext() else { return }
    for (i, edge) in model.edges.enumerated() {
      let fade = light.value(light.edges[i])
      context.setAlpha(CGFloat(opening * fade.x * (density + (1 - density) * fade.y)))
      let ink = style.highlight(edge, source: light.lastFocus)
      context.setLineWidth(CGFloat(style.width + (ink.width - style.width) * fade.y))
      UIColor(graph: style.edge + (ink.color - style.edge) * fade.y).setStroke()
      let a = Int(edge.source), b = Int(edge.target)
      context.move(to: CGPoint(points[a]))
      context.addLine(to: CGPoint(points[b]))
      if model.arrow {
        arrow(a, b, context)
        if edge.reciprocal { arrow(b, a, context) }
      }
      context.strokePath()
    }
    for i in points.indices {
      let fade = light.value(light.nodes[i]), dot = style.dots[i]
      context.setAlpha(CGFloat(opening * fade.x))
      UIColor(graph: dot.color + (dot.highlight - dot.color) * fade.y).setFill()
      let p = CGPoint(points[i]), r = CGFloat(radii[i])
      let box = CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)
      context.fillEllipse(in: box)
      let width = dot.width + (dot.highlightWidth - dot.width) * fade.y
      if width > 0 {
        UIColor(graph: dot.border + (dot.highlightBorder - dot.border) * fade.y).setStroke()
        context.setLineWidth(CGFloat(width))
        context.strokeEllipse(in: box)
      }
    }
  }

  private func arrow(_ a: Int, _ b: Int, _ context: CGContext) {
    let v = points[b] - points[a]
    let axis = v / max(simd_length(v), 0.0001)
    let tip = points[b] - axis * radii[b]
    let n = GraphPoint(-axis.y, axis.x)
    context.move(to: CGPoint(tip - 6 * axis + 3 * n))
    context.addLine(to: CGPoint(tip))
    context.addLine(to: CGPoint(tip - 6 * axis - 3 * n))
  }
}
