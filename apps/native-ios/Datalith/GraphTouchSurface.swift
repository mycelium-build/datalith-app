import SwiftUI

struct GraphInput: UIViewRepresentable {
  @Environment(\.themeRevision) private var appearance
  let scene: GraphScene
  let dispatch: (Action) -> Void
  let report: (ViewPosition) -> Void
  func makeUIView(context: Context) -> GraphTouchSurface { GraphTouchSurface() }
  func updateUIView(_ view: GraphTouchSurface, context: Context) {
    view.dispatch = dispatch
    view.report = report
    view.install(scene)
    if view.appearance != appearance { view.appearance = appearance; view.setNeedsDisplay() }
  }
  static func dismantleUIView(_ view: GraphTouchSurface, coordinator: ()) { view.stop() }
}

/// The graph's canvas: a display link pulls the core's frames, and touches go to its session.
final class GraphTouchSurface: UIView {
  var dispatch: ((Action) -> Void)?
  var report: ((ViewPosition) -> Void)?
  var appearance = -1
  private(set) var scene: GraphScene?
  private var link: CADisplayLink?
  private var previousTime: CFTimeInterval?
  private var fast = false
  private var reported = true
  private var touchesDown = Set<UITouch>()
  private var start = CGPoint.zero
  private var candidate: UInt32?
  private var moved = false
  private var held = false
  private var usedTwoFingers = false
  private var hold: Task<Void, Never>?
  private var pinch: (midpoint: CGPoint, distance: CGFloat)?
  private var lastTap: (time: TimeInterval, point: CGPoint)?
  /// The S7I pacing measurement, in debug builds: frame intervals of each burst of motion.
  private var pacing: [Double] = []

  override init(frame: CGRect) {
    super.init(frame: frame)
    isOpaque = false
    contentMode = .redraw
    registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitPreferredContentSizeCategory.self]) {
      (view: GraphTouchSurface, _: UITraitCollection) in
      view.measure()
      view.setNeedsDisplay()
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
    accessibilityLabel = scene.model.labels.canvas
    accessibilityElements = scene.model.nodes.indices.map {
      GraphNodeElement(index: $0, surface: self)
    }
    measure()
    scene.resize(bounds.size)
    setNeedsDisplay()
    resume()
  }

  private func measure() {
    scene?.measureLabels(ThemeFonts.ui(.interface, .caption1, traits: traitCollection))
  }

  override func draw(_ rect: CGRect) {
    guard let scene, let context = UIGraphicsGetCurrentContext() else { return }
    scene.draw(in: context, traits: traitCollection)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    scene?.resize(bounds.size)
    setNeedsDisplay()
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
    invalidateLink()
    scene = nil
  }

  private func resume() {
    guard window != nil, scene != nil else { return }
    if link == nil {
      let display = CADisplayLink(target: self, selector: #selector(frame(_:)))
      display.add(to: .main, forMode: .common)
      link = display
      fast = false
    }
    pace(fast: true)
  }

  /// Full rate while the graph moves; a slow look-in while it rests, as Fit and Find reach the
  /// session through the core thread.
  private func pace(fast: Bool) {
    guard let link, self.fast != fast || link.preferredFrameRateRange.preferred == nil else { return }
    self.fast = fast
    let rate = Float(window?.windowScene?.screen.maximumFramesPerSecond ?? 60)
    link.preferredFrameRateRange =
      fast
      ? CAFrameRateRange(minimum: min(60, rate), maximum: rate, preferred: rate)
      : CAFrameRateRange(minimum: 8, maximum: 10, preferred: 10)
  }

  @objc private func frame(_ display: CADisplayLink) {
    guard let scene else { return }
    let now = display.targetTimestamp
    let dt = previousTime.map { now - $0 } ?? 0
    previousTime = now
    let before = scene.frame
    scene.pull(dt: fast ? dt : 0)
    if scene.frame != before { setNeedsDisplay() }
    let moving = scene.active || !touchesDown.isEmpty
    if moving {
      reported = false
      if fast, dt > 0 { pacing.append(dt) }
    } else if !reported {
      reported = true
      report?(scene.session.position())
      logPacing(nodes: scene.model.nodes.count)
    }
    pace(fast: moving)
  }

  private func logPacing(nodes: Int) {
    #if DEBUG
      defer { pacing.removeAll() }
      guard pacing.count >= 30 else { return }
      let sorted = pacing.sorted()
      let mean = pacing.reduce(0, +) / Double(pacing.count)
      let p95 = sorted[min(sorted.count - 1, sorted.count * 95 / 100)]
      NSLog(
        "DatalithGraph pacing nodes=%d frames=%d fps=%.1f mean=%.2fms p95=%.2fms max=%.2fms",
        nodes, pacing.count, 1 / mean, mean * 1000, p95 * 1000, (sorted.last ?? 0) * 1000)
    #endif
  }

  /// The node under `point`, without taking it: a touch there is the graph's, not the drawer's.
  func node(at point: CGPoint) -> UInt32? {
    scene?.session.hit(x: Float(point.x), y: Float(point.y))
  }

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
    pace(fast: true)
    if touchesDown.count > 1 {
      usedTwoFingers = true
      hold?.cancel()
      scene.session.release()
      candidate = nil
      pinch = pair()
      return
    }
    guard let touch = touches.first else { return }
    start = touch.location(in: self)
    candidate = scene.session.press(x: Float(start.x), y: Float(start.y))
    if candidate != nil {
      let point = start
      hold = Task { [weak self] in
        try? await Task.sleep(for: .milliseconds(500))
        guard !Task.isCancelled, let self, let scene = self.scene else { return }
        self.held = scene.session.longPress(x: Float(point.x), y: Float(point.y)) != nil
        if self.held { UIImpactFeedbackGenerator(style: .light).impactOccurred() }
      }
    }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    guard let scene else { return }
    if usedTwoFingers {
      if let now = pair(), let before = pinch {
        scene.session.pinch(
          fromX: Float(before.midpoint.x), fromY: Float(before.midpoint.y),
          toX: Float(now.midpoint.x), toY: Float(now.midpoint.y),
          scale: Float(now.distance / before.distance))
        pinch = now
      }
      return
    }
    guard let point = touches.first?.location(in: self) else { return }
    if moved || hypot(point.x - start.x, point.y - start.y) >= 8 {
      hold?.cancel()
      moved = true
      if candidate != nil { scene.session.drag(x: Float(point.x), y: Float(point.y)) }
    }
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    touchesDown.subtract(touches)
    guard touchesDown.isEmpty else { return }
    if !usedTwoFingers && !held && !moved, let scene {
      if let path = scene.session.tap(x: Float(start.x), y: Float(start.y)) {
        lastTap = nil
        dispatch?(.baseRowOpened(path: path))
      } else if let last = lastTap, (touches.first?.timestamp ?? 0) - last.time < 0.35,
        hypot(start.x - last.point.x, start.y - last.point.y) <= 20
      {
        scene.session.zoomAt(x: Float(start.x), y: Float(start.y), factor: 2)
        lastTap = nil
      } else {
        lastTap = (touches.first?.timestamp ?? 0, start)
      }
    } else {
      lastTap = nil
    }
    cancelTouch()
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { cancelTouch() }

  private func cancelTouch() {
    hold?.cancel()
    scene?.session.release()
    candidate = nil
    moved = false
    held = false
    usedTwoFingers = false
    pinch = nil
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
    if let scene = surface.scene {
      let node = scene.model.nodes[index]
      // The label as the canvas draws it, its class as the value: a file name would read like
      // the sidebar's row of the same file.
      accessibilityLabel = node.label
      accessibilityValue = node.className
      accessibilityIdentifier = "graph.node." + node.path
      accessibilityCustomActions = [
        UIAccessibilityCustomAction(name: scene.model.labels.neighbours) {
          [weak surface] _ in
          surface?.dispatch?(.graphNeighboursShown(path: node.path))
          return true
        }
      ]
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
      scene?.session.find(node: UInt32(index), animated: false)
    }
  }

  override func accessibilityActivate() -> Bool {
    guard let surface, let scene else { return false }
    surface.dispatch?(.baseRowOpened(path: scene.model.nodes[index].path))
    return true
  }
}
