import SwiftUI

struct BaseGraph: View {
  let graph: MobileGraph
  let fit: Int
  @Binding var finding: Bool
  let open: (String) -> Void
  @State private var model: GraphModel
  @State private var query = ""
  @State private var selection = GraphSelection.all
  @State private var destination: UInt32?

  init(graph: MobileGraph, fit: Int, finding: Binding<Bool>, open: @escaping (String) -> Void) {
    self.graph = graph
    self.fit = fit
    _finding = finding
    self.open = open
    _model = State(initialValue: graph.model())
  }

  var body: some View {
    let matches = matches()
    GraphInput(graph: graph, model: model, fit: fit, destination: destination,
      selection: matches.map { .matches(Set($0)) } ?? selection, select: { selection = $0 }, open: open)
      .overlay(alignment: .topLeading) {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          ForEach(model.legend.indices, id: \.self) { i in
            let item = model.legend[i]
            let group = GraphSelection.group(UInt32(i))
            Button { selection = selection == group ? .all : group } label: {
              HStack {
                Circle().fill(Color(graphColor(item.color, Colors.graphNode))).frame(width: 10, height: 10)
                Text(item.name).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
              }.frame(minHeight: 32).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .opacity(selection == group || !selection.isGroup ? 1 : 0.4)
            .accessibilityAddTraits(selection == group ? .isSelected : [])
          }
        }
        .padding(.horizontal, Tokens.marginIos)
        .opacity(finding ? 0 : 1)
      }
      .overlay(alignment: .bottom) {
        if finding {
          VStack {
            ScrollView(.horizontal) {
              HStack {
                if matches?.isEmpty == true { Text("No Notes Found").textStyle(.uiSecondary) }
                ForEach((matches ?? []).prefix(6), id: \.self) { i in
                  Button(model.nodes[Int(i)].label) {
                    selection = .node(i)
                    destination = i
                    finding = false
                  }.buttonStyle(.glass)
                }
              }
            }.scrollIndicators(.hidden)
            FindInView(query: $query) { finding = false }
          }.padding(Tokens.fib13)
        }
      }
      .onChange(of: fit) { destination = nil; selection = .all }
      .onChange(of: finding) {
        if finding { destination = nil; selection = .all; query = "" }
      }
  }

  private func matches() -> [UInt32]? {
    let name = query.trimmingCharacters(in: .whitespacesAndNewlines)
    guard finding, !name.isEmpty else { return nil }
    return model.nodes.indices.filter { model.nodes[$0].label.localizedStandardContains(name) }.map(UInt32.init)
  }
}

private struct GraphLight {
  private var oldNodes: [CGFloat] = []
  private var oldEdges: [CGFloat] = []
  private var nodes: [CGFloat] = []
  private var edges: [CGFloat] = []
  private var start: CFTimeInterval = 0
  private var fraction: CGFloat = 1

  var finished: Bool { fraction == 1 }

  mutating func fade(to visible: Set<UInt32>?, focus: UInt32?, model: GraphModel) {
    oldNodes = model.nodes.indices.map(node)
    oldEdges = model.edges.indices.map(edge)
    func lit(_ i: UInt32) -> Bool { visible?.contains(i) ?? true }
    nodes = model.nodes.indices.map { lit(UInt32($0)) ? 1 : 0.22 }
    edges = model.edges.map { edge in
      let linked = focus == edge.source || focus == edge.target
      return linked || (focus == nil && lit(edge.source) && lit(edge.target)) ? 1 : 0.25
    }
    start = CACurrentMediaTime()
    fraction = UIAccessibility.isReduceMotionEnabled ? 1 : 0
  }

  mutating func advance(_ time: CFTimeInterval) {
    guard !finished else { return }
    fraction = min(1, (time - start) / 0.22)
  }

  func node(_ i: Int) -> CGFloat { nodes.isEmpty ? 1 : oldNodes[i] + (nodes[i] - oldNodes[i]) * fraction }
  func edge(_ i: Int) -> CGFloat { edges.isEmpty ? 1 : oldEdges[i] + (edges[i] - oldEdges[i]) * fraction }
}

private enum GraphSelection: Equatable {
  case all, node(UInt32), group(UInt32), matches(Set<UInt32>)

  var isGroup: Bool {
    if case .group = self { return true }
    return false
  }
}

private func graphColor(_ rgba: UInt32?, _ fallback: Color) -> UIColor {
  guard let rgba else { return UIColor(fallback) }
  let channel = { (shift: UInt32) in CGFloat(rgba >> shift & 0xff) / 255 }
  return UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
}

private struct GraphInput: UIViewRepresentable {
  let graph: MobileGraph
  let model: GraphModel
  let fit: Int
  let destination: UInt32?
  let selection: GraphSelection
  let select: (GraphSelection) -> Void
  let open: (String) -> Void

  func makeUIView(context: Context) -> GraphSurface { GraphSurface(graph: graph, model: model) }
  func updateUIView(_ view: GraphSurface, context: Context) {
    view.update(fit: fit, destination: destination, selection: selection, select: select, open: open)
  }
  static func dismantleUIView(_ view: GraphSurface, coordinator: ()) { view.stop() }
}

final class GraphSurface: UIView {
  private let graph: MobileGraph
  private let model: GraphModel
  private var positions: [CGPoint] = []
  private var camera = GraphCamera(zoom: 1, panX: 0, panY: 0)
  private var fitting = true
  private var fitID = 0
  private var destination: UInt32?
  private var flight: (start: CFTimeInterval, from: GraphCamera, to: GraphCamera)?
  private var drift = CGPoint.zero
  private var previousTime = CACurrentMediaTime()
  private var selection = GraphSelection.all
  private var select: ((GraphSelection) -> Void)?
  private var light = GraphLight()
  private var settled = false
  private var active: UInt32?
  private var display: CADisplayLink?
  private var working = false
  private var labels: Set<UInt32> = []
  private var displayed: Set<Int> = []
  private var open: ((String) -> Void)?
  private var held: UInt32?
  private var dragOffset = CGPoint.zero
  private var pinchOrigin = CGPoint.zero
  private var zoom: CGFloat { CGFloat(camera.zoom) }

  init(graph: MobileGraph, model: GraphModel) {
    self.graph = graph
    self.model = model
    super.init(frame: .zero)
    isOpaque = false
    clipsToBounds = true
    let pan = UIPanGestureRecognizer(target: self, action: #selector(drag))
    pan.maximumNumberOfTouches = 1
    addGestureRecognizer(pan)
    addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap)))
    addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinch)))
    let hold = UILongPressGestureRecognizer(target: self, action: #selector(drag))
    hold.minimumPressDuration = 0.42
    addGestureRecognizer(hold)
    registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitPreferredContentSizeCategory.self]) {
      (view: GraphSurface, _: UITraitCollection) in view.setNeedsDisplay()
    }
    let link = CADisplayLink(target: self, selector: #selector(tick))
    link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
    link.add(to: .main, forMode: .common)
    display = link
  }

  required init?(coder: NSCoder) { nil }

  func stop() { display?.invalidate(); display = nil }

  override func layoutSubviews() {
    super.layoutSubviews()
    if fitting && flight == nil { fitAll() }
    refresh()
  }

  fileprivate func update(fit: Int, destination: UInt32?, selection: GraphSelection,
                          select: @escaping (GraphSelection) -> Void, open: @escaping (String) -> Void) {
    self.open = open
    self.select = select
    if self.selection != selection {
      self.selection = selection
      updateLight()
    }
    if fit != fitID {
      fitID = fit
      self.destination = nil
      fly(to: graph.fit(width: Float(bounds.width), height: Float(bounds.height)), fitting: true)
    } else if self.destination != destination {
      self.destination = destination
      guard let destination, positions.indices.contains(Int(destination)) else { return }
      let p = positions[Int(destination)]
      let scale = graph.fit(width: Float(bounds.width), height: Float(bounds.height)).zoom * 2
      fly(to: GraphCamera(zoom: scale, panX: -Float(p.x) * scale, panY: -Float(p.y) * scale), fitting: false)
    }
  }

  private func fly(to camera: GraphCamera, fitting: Bool) {
    self.fitting = fitting
    drift = .zero
    if UIAccessibility.isReduceMotionEnabled {
      flight = nil
      self.camera = camera
      refresh()
    } else {
      flight = (CACurrentMediaTime(), self.camera, camera)
      display?.isPaused = false
    }
  }

  private func animate(_ time: CFTimeInterval) {
    defer { previousTime = time }
    if let flight {
      let progress = min(1, max(0, (time - flight.start) / 0.48))
      let fraction = Float(1 - pow(1 - progress, 3))
      let to = fitting ? graph.fit(width: Float(bounds.width), height: Float(bounds.height)) : flight.to
      camera.zoom = flight.from.zoom + (to.zoom - flight.from.zoom) * fraction
      camera.panX = flight.from.panX + (to.panX - flight.from.panX) * fraction
      camera.panY = flight.from.panY + (to.panY - flight.from.panY) * fraction
      if progress == 1 {
        self.flight = nil
        if fitting { fitAll() }
      }
    } else if drift != .zero {
      let decay = pow(0.93, min(4, (time - previousTime) * 60))
      camera.panX += Float(drift.x * (1 - decay) / 0.07)
      camera.panY += Float(drift.y * (1 - decay) / 0.07)
      drift = hypot(drift.x, drift.y) * decay < 0.15 ? .zero :
        CGPoint(x: drift.x * decay, y: drift.y * decay)
    }
  }

  private func fitAll() {
    guard bounds.width > 0 && bounds.height > 0 else { return }
    camera = graph.fit(width: Float(bounds.width), height: Float(bounds.height))
  }

  @objc private func tick() {
    guard window != nil else { return }
    let time = CACurrentMediaTime()
    animate(time)
    light.advance(time)
    if settled && held == nil {
      display?.isPaused = flight == nil && drift == .zero && light.finished
      refresh()
      return
    }
    guard !working else { return }
    working = true
    Task {
      let frame = await Task.detached { [graph, held] in
        graph.advance(budgetMicros: 1000, pinned: held)
      }.value
      working = false
      let firstFrame = positions.isEmpty
      positions = frame.positions.withUnsafeBytes { bytes in
        stride(from: 0, to: bytes.count, by: 8).map { offset in
          CGPoint(x: CGFloat(bytes.loadUnaligned(fromByteOffset: offset, as: Float.self)),
            y: CGFloat(bytes.loadUnaligned(fromByteOffset: offset + 4, as: Float.self)))
        }
      }
      if fitting && flight == nil {
        fitAll()
        if firstFrame && !positions.isEmpty && !UIAccessibility.isReduceMotionEnabled {
          let full = camera
          camera.zoom *= 0.12
          camera.panX *= 0.12
          camera.panY *= 0.12
          fly(to: full, fitting: true)
        }
      }
      settled = frame.settled
      refresh()
    }
  }

  private func refresh() {
    labels = Set(graph.labels(camera: camera, width: Float(bounds.width), height: Float(bounds.height), focused: active))
    setNeedsDisplay()
  }

  private func updateLight() {
    let choice = held.map(GraphSelection.node) ?? selection
    active = nil
    let visible: Set<UInt32>?
    switch choice {
    case .all: visible = nil
    case .node(let index):
      active = index
      visible = Set(graph.neighbours(node: index)).union([index])
    case .group(let group):
      visible = Set(model.nodes.indices.filter { model.nodes[$0].classIndex == group }.map(UInt32.init))
    case .matches(let indices): visible = indices
    }
    light.fade(to: visible, focus: active, model: model)
    display?.isPaused = false
    refresh()
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    flight = nil
    drift = .zero
    super.touchesBegan(touches, with: event)
  }

  private func screen(_ point: CGPoint) -> CGPoint {
    CGPoint(x: bounds.midX + CGFloat(camera.panX) + point.x * zoom,
      y: bounds.midY + CGFloat(camera.panY) + point.y * zoom)
  }

  private func world(_ point: CGPoint) -> CGPoint {
    CGPoint(x: (point.x - bounds.midX - CGFloat(camera.panX)) / zoom,
      y: (point.y - bounds.midY - CGFloat(camera.panY)) / zoom)
  }

  private func hit(_ point: CGPoint) -> UInt32? {
    var best: UInt32?
    var nearest = CGFloat.infinity
    for (i, p) in positions.enumerated() {
      let location = screen(p)
      let distance = hypot(location.x - point.x, location.y - point.y)
      if distance <= max(Tokens.rowIos / 2, CGFloat(model.nodes[i].radius) * zoom) && distance < nearest {
        nearest = distance
        best = UInt32(i)
      }
    }
    return best
  }

  @objc private func tap(_ gesture: UITapGestureRecognizer) {
    if let index = hit(gesture.location(in: self)) { open?(model.nodes[Int(index)].path) }
    else { select?(.all) }
  }

  @objc private func pinch(_ gesture: UIPinchGestureRecognizer) {
    let point = gesture.location(in: self)
    fitting = false
    drift = .zero
    flight = nil
    if gesture.state == .began { pinchOrigin = world(point) }
    camera.zoom = Float(min(8, max(min(0.02, zoom), zoom * gesture.scale)))
    gesture.scale = 1
    camera.panX = Float(point.x - bounds.midX - pinchOrigin.x * zoom)
    camera.panY = Float(point.y - bounds.midY - pinchOrigin.y * zoom)
    refresh()
  }

  @objc private func drag(_ gesture: UIGestureRecognizer) {
    let point = gesture.location(in: self)
    let pan = gesture as? UIPanGestureRecognizer
    if gesture.state == .began {
      let delta = pan?.translation(in: self) ?? .zero
      let start = CGPoint(x: point.x - delta.x, y: point.y - delta.y)
      held = hit(start)
      if let held {
        let p = screen(positions[Int(held)])
        dragOffset = CGPoint(x: p.x - start.x, y: p.y - start.y)
        if pan == nil { select?(.node(held)) }
        updateLight()
      }
      fitting = false
      drift = .zero
      flight = nil
    }
    if gesture.state == .ended || gesture.state == .cancelled {
      if held != nil {
        held = nil
        updateLight()
      } else if let pan, gesture.state == .ended, !UIAccessibility.isReduceMotionEnabled {
        let v = pan.velocity(in: self)
        drift = CGPoint(x: v.x / 60, y: v.y / 60)
        previousTime = CACurrentMediaTime()
        display?.isPaused = false
      }
    } else if let held {
      let p = world(CGPoint(x: point.x + dragOffset.x, y: point.y + dragOffset.y))
      settled = false
      _ = graph.moveNode(node: held, x: Float(p.x), y: Float(p.y))
      display?.isPaused = false
    } else if let pan {
      let delta = pan.translation(in: self)
      camera.panX += Float(delta.x)
      camera.panY += Float(delta.y)
      pan.setTranslation(.zero, in: self)
    }
    refresh()
  }

  override func draw(_ rect: CGRect) {
    guard let context = UIGraphicsGetCurrentContext(), positions.count == model.nodes.count else { return }
    let points = positions.map(screen)
    for (i, edge) in model.edges.enumerated() { drawEdge(edge, points, context, i) }
    let font = UIFontMetrics(forTextStyle: .caption1).scaledFont(for:
      UIFont(name: FontFamily.ibmPlexSans.postScriptName(weight: 400), size: 13) ?? .preferredFont(forTextStyle: .caption1))
    for (i, node) in model.nodes.enumerated() {
      drawNode(node, index: UInt32(i), at: points[i], context: context)
    }
    context.setAlpha(1)
    drawLabels(points, font)

  }

  private func drawEdge(_ edge: GraphEdge, _ points: [CGPoint], _ context: CGContext, _ i: Int) {
    let linked = active == edge.source || active == edge.target
    context.setAlpha(light.edge(i))
    let color = linked ? UIColor(Colors.text) : graphColor(model.stroke.color, Colors.graphEdge)
    color.setStroke()
    context.setLineWidth(max(0.75, CGFloat(model.stroke.width)))
    let a = points[Int(edge.source)], b = points[Int(edge.target)]
    context.move(to: a)
    context.addLine(to: b)
    context.strokePath()
    if model.arrow {
      arrow(from: a, to: b, end: edge.target, context)
      if edge.reciprocal { arrow(from: b, to: a, end: edge.source, context) }
    }
  }

  private func arrow(from a: CGPoint, to b: CGPoint, end: UInt32, _ context: CGContext) {
    let angle = atan2(b.y - a.y, b.x - a.x)
    let radius = max(4, CGFloat(model.nodes[Int(end)].radius) * zoom)
    context.saveGState()
    context.translateBy(x: b.x, y: b.y)
    context.rotate(by: angle)
    context.move(to: CGPoint(x: -radius - 6, y: -3))
    context.addLine(to: CGPoint(x: -radius, y: 0))
    context.addLine(to: CGPoint(x: -radius - 6, y: 3))
    context.strokePath()
    context.restoreGState()
  }

  private func drawNode(_ node: GraphNode, index: UInt32, at point: CGPoint, context: CGContext) {
    let focus = active == index
    context.setAlpha(light.node(Int(index)))
    let radius = max(4, CGFloat(node.radius) * zoom)
    let frame = CGRect(x: point.x - radius, y: point.y - radius, width: radius * 2, height: radius * 2)
    graphColor(node.color, Colors.graphNode).setFill()
    context.fillEllipse(in: frame)
    if focus || node.border.width > 0 {
      graphColor(focus ? nil : node.border.color, Colors.surface).setStroke()
      context.setLineWidth(focus ? 2 : CGFloat(node.border.width))
      context.strokeEllipse(in: frame)
    }
  }

  private func drawLabels(_ points: [CGPoint], _ font: UIFont) {
    let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor(Colors.text)]
    var occupied: [CGRect] = []
    let previous = displayed
    displayed.removeAll(keepingCapacity: true)
    let candidates = model.nodes.indices.filter {
      bounds.contains(points[$0]) && (labels.isEmpty || labels.contains(UInt32($0)) || previous.contains($0))
    }
    let priority = { (i: Int) in
      if self.active == UInt32(i) { return 0 }
      if previous.contains(i) { return 1 }
      return self.labels.contains(UInt32(i)) ? 2 : 3
    }
    for i in candidates.sorted(by: { priority($0) < priority($1) }) {
      let node = model.nodes[i]
      let text = node.label as NSString
      let size = text.size(withAttributes: attributes)
      let x = max(0, min(bounds.width - size.width, points[i].x - size.width / 2))
      let y = points[i].y + max(4, CGFloat(node.radius) * zoom) + 2
      let box = CGRect(origin: CGPoint(x: x, y: y), size: size)
      guard box.maxY <= bounds.height, !occupied.contains(where: { $0.intersects(box) }) else { continue }
      occupied.append(box.insetBy(dx: -4, dy: -2))
      displayed.insert(i)
      UIGraphicsGetCurrentContext()?.setAlpha(light.node(i))
      text.draw(at: box.origin, withAttributes: attributes)
    }
  }
}
