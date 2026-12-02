import SwiftUI

struct GraphInput: UIViewRepresentable {
  @Environment(\.themeRevision) private var appearance
  let scene: GraphScene
  let open: (String) -> Void
  func makeUIView(context: Context) -> GraphTouchSurface { GraphTouchSurface() }
  func updateUIView(_ view: GraphTouchSurface, context: Context) {
    view.open = open
    view.install(scene)
    if view.appearance != appearance { view.appearance = appearance; view.setNeedsDisplay() }
  }
  static func dismantleUIView(_ view: GraphTouchSurface, coordinator: ()) { view.stop() }
}

final class GraphTouchSurface: UIView {
  var open: ((String) -> Void)?
  var appearance = -1
  private(set) var scene: GraphScene?
  private var link: CADisplayLink?
  private var previousTime: CFTimeInterval?
  private var touchesDown = Set<UITouch>()
  private var start = CGPoint.zero
  private var grabOffset = CGVector.zero
  private var candidate: Int?
  private var moved = false
  private var held = false
  private var usedTwoFingers = false
  private var hold: Task<Void, Never>?
  private var pinch: (world: CGPoint, zoom: CGFloat, distance: CGFloat)?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isOpaque = false
    contentMode = .redraw
    registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitPreferredContentSizeCategory.self]) {
      (view: GraphTouchSurface, _: UITraitCollection) in view.setNeedsDisplay()
    }
  }

  required init?(coder: NSCoder) { nil }

  func install(_ scene: GraphScene) {
    guard self.scene !== scene else { return }
    stop()
    self.scene = scene
    isMultipleTouchEnabled = true
    isAccessibilityElement = false
    accessibilityContainerType = .semanticGroup
    accessibilityIdentifier = "graph.canvas"
    accessibilityElements = scene.data.nodes.indices.map {
      GraphNodeElement(index: $0, surface: self)
    }
    scene.redraw = { [weak self] in self?.setNeedsDisplay() }
    scene.resize(bounds.size)
    setNeedsDisplay()
    scene.wake = { [weak self] in self?.resume() }
    resume()
  }

  override func draw(_ rect: CGRect) {
    guard let scene, let context = UIGraphicsGetCurrentContext() else { return }
    scene.draw(in: context, traits: traitCollection)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    scene?.resize(bounds.size)
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil { invalidateLink() } else { resume() }
  }

  private func invalidateLink() {
    link?.invalidate()
    link = nil
    previousTime = nil
  }

  func stop() {
    cancelTouch()
    scene?.redraw = nil
    scene?.wake = nil
    invalidateLink()
    scene = nil
  }

  private func resume() {
    guard let window, scene != nil else { return }
    if link == nil {
      let display = CADisplayLink(target: self, selector: #selector(frame(_:)))
      let rate = Float(window.windowScene?.screen.maximumFramesPerSecond ?? 60)
      display.preferredFrameRateRange = CAFrameRateRange(
        minimum: min(60, rate), maximum: rate, preferred: rate)
      display.add(to: .main, forMode: .common)
      link = display
    }
    link?.isPaused = false
  }

  @objc private func frame(_ display: CADisplayLink) {
    let now = display.targetTimestamp
    let dt = previousTime.map { now - $0 } ?? (now - display.timestamp)
    previousTime = now
    if scene?.tick(dt: dt, time: now) != true {
      display.isPaused = true
      previousTime = nil
    }
  }

  func node(at point: CGPoint) -> Int? { scene?.hit(point) }

  private func pair() -> (midpoint: CGPoint, distance: CGFloat)? {
    guard touchesDown.count == 2 else { return nil }
    let points = touchesDown.map { $0.location(in: self) }
    return (
      CGPoint(x: (points[0].x + points[1].x) / 2, y: (points[0].y + points[1].y) / 2),
      max(1, hypot(points[0].x - points[1].x, points[0].y - points[1].y))
    )
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let scene else { return }
    touchesDown.formUnion(touches)
    if touchesDown.count > 1 {
      usedTwoFingers = true
      hold?.cancel()
      if moved && candidate != nil { scene.release() }
      candidate = nil
      scene.beginInteraction()
      if let pair = pair() {
        pinch = (
          scene.camera.world(pair.midpoint, in: bounds.size), scene.camera.zoom, pair.distance
        )
      }
      return
    }
    guard let touch = touches.first else { return }
    start = touch.location(in: self)
    candidate = node(at: start)
    if let candidate {
      scene.beginInteraction()
      let center = scene.camera.screen(scene.positions[candidate].cg, in: bounds.size)
      grabOffset = CGVector(dx: center.x - start.x, dy: center.y - start.y)
      hold = Task { [weak self] in
        try? await Task.sleep(for: .milliseconds(500))
        guard !Task.isCancelled, let self else { return }
        self.held = true
        scene.select(candidate)
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
      }
    }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let scene else { return }
    if usedTwoFingers {
      if let pair = pair(), let pinch {
        scene.panning = true
        scene.camera = .anchored(
          pinch.world, at: pair.midpoint,
          zoom: pinch.zoom * pair.distance / pinch.distance, in: bounds.size)
      }
      return
    }
    guard let point = touches.first?.location(in: self) else { return }
    if moved || hypot(point.x - start.x, point.y - start.y) >= 8 {
      hold?.cancel()
      moved = true
      if let candidate {
        scene.drag(candidate, to: CGPoint(x: point.x + grabOffset.dx, y: point.y + grabOffset.dy))
      }
    }
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    touchesDown.subtract(touches)
    guard touchesDown.isEmpty else { return }
    if !usedTwoFingers && !held && !moved, let scene {
      if let candidate { open?(scene.data.nodes[candidate].path) } else { scene.select(nil) }
    }
    cancelTouch()
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { cancelTouch() }

  private func cancelTouch() {
    hold?.cancel()
    if moved && candidate != nil { scene?.release() }
    candidate = nil
    moved = false
    held = false
    usedTwoFingers = false
    pinch = nil
    scene?.panning = false
    touchesDown.removeAll()
  }
}

private final class GraphNodeElement: UIAccessibilityElement {
  weak var surface: GraphTouchSurface?
  private weak var originalScene: GraphScene?
  let index: Int

  private var scene: GraphScene? {
    guard surface?.scene === originalScene else { return nil }
    return originalScene
  }

  init(index: Int, surface: GraphTouchSurface) {
    self.surface = surface
    originalScene = surface.scene
    self.index = index
    super.init(accessibilityContainer: surface)
    if let node = surface.scene?.data.nodes[index] {
      accessibilityLabel = node.label
      accessibilityIdentifier = "graph.node." + node.path
    }
  }

  override var accessibilityFrameInContainerSpace: CGRect {
    get { scene?.hitFrame(index) ?? .zero }
    set {}
  }

  override var accessibilityFrame: CGRect {
    get {
      guard let surface else { return .zero }
      return UIAccessibility.convertToScreenCoordinates(
        accessibilityFrameInContainerSpace, in: surface)
    }
    set {}
  }

  override var accessibilityTraits: UIAccessibilityTraits {
    get { scene?.selected == index ? [.button, .selected] : .button }
    set {}
  }

  override func accessibilityElementDidBecomeFocused() {
    super.accessibilityElementDidBecomeFocused()
    if let surface, !surface.bounds.intersects(accessibilityFrameInContainerSpace) {
      scene?.find(index, animated: false)
    }
  }

  override func accessibilityActivate() -> Bool {
    guard let surface, let scene else { return false }
    surface.open?(scene.data.nodes[index].path)
    return true
  }
}
