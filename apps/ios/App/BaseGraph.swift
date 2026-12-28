import SwiftUI

struct BaseGraph: View {
  let graph: MobileGraph
  let fit: Int
  @Binding var finding: Bool
  let open: (String) -> Void
  @State private var model: GraphModel
  @State private var query = ""
  @State private var focus: UInt32?

  init(graph: MobileGraph, fit: Int, finding: Binding<Bool>, open: @escaping (String) -> Void) {
    self.graph = graph
    self.fit = fit
    _finding = finding
    self.open = open
    _model = State(initialValue: graph.model())
  }

  var body: some View {
    GraphInput(graph: graph, model: model, fit: fit, focus: focus, open: open)
      .overlay(alignment: .topLeading) {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          ForEach(model.legend, id: \.name) { item in
            HStack {
              Circle().fill(Color(graphColor(item.color, Colors.graphNode))).frame(width: 10, height: 10)
              Text(item.name).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
            }
          }
        }
        .padding(.horizontal, Tokens.marginIos)
        .allowsHitTesting(false)
      }
      .overlay(alignment: .bottom) {
        if finding {
          VStack {
            ScrollView(.horizontal) {
              HStack {
                ForEach(model.nodes.indices.filter(matches), id: \.self) { i in
                  Button(model.nodes[i].label) { focus = UInt32(i); finding = false }
                    .buttonStyle(.glass)
                }
              }
            }.scrollIndicators(.hidden)
            FindInView(query: $query) { finding = false }
          }.padding(Tokens.fib13)
        }
      }
      .onChange(of: fit) { focus = nil }
  }

  private func matches(_ i: Int) -> Bool {
    query.isEmpty || model.nodes[i].label.localizedCaseInsensitiveContains(query)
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
  let focus: UInt32?
  let open: (String) -> Void

  func makeUIView(context: Context) -> GraphSurface { GraphSurface(graph: graph, model: model) }
  func updateUIView(_ view: GraphSurface, context: Context) {
    view.update(fit: fit, focus: focus, open: open)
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
  private var target: UInt32?
  private var active: UInt32?
  private var neighbours: Set<UInt32> = []
  private var display: CADisplayLink?
  private var working = false
  private var labels: Set<UInt32> = []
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
    hold.minimumPressDuration = 0.3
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
    if fitting { fitAll() }
    refresh()
  }

  func update(fit: Int, focus: UInt32?, open: @escaping (String) -> Void) {
    self.open = open
    if fit != fitID {
      fitID = fit
      fitting = true
      target = nil
      select(nil)
      fitAll()
      refresh()
    } else if target != focus, let focus {
      target = focus
      fitting = false
      select(focus)
      center(focus)
      refresh()
    }
  }

  private func center(_ index: UInt32) {
    guard positions.indices.contains(Int(index)) else { return }
    let p = positions[Int(index)]
    camera.panX = -Float(p.x) * camera.zoom
    camera.panY = -Float(p.y) * camera.zoom
  }

  private func fitAll() {
    guard bounds.width > 0 && bounds.height > 0 else { return }
    camera = graph.fit(width: Float(bounds.width), height: Float(bounds.height))
  }

  @objc private func tick() {
    guard !working, window != nil else { return }
    working = true
    Task {
      let frame = await Task.detached { [graph, held] in
        graph.advance(budgetMicros: 1000, pinned: held)
      }.value
      working = false
      positions = frame.positions.withUnsafeBytes { bytes in
        stride(from: 0, to: bytes.count, by: 8).map { offset in
          CGPoint(x: CGFloat(bytes.loadUnaligned(fromByteOffset: offset, as: Float.self)),
            y: CGFloat(bytes.loadUnaligned(fromByteOffset: offset + 4, as: Float.self)))
        }
      }
      if fitting { fitAll() } else if let target { center(target) }
      if frame.settled && held == nil { display?.isPaused = true }
      refresh()
    }
  }

  private func refresh() {
    labels = Set(graph.labels(camera: camera, width: Float(bounds.width), height: Float(bounds.height), focused: active))
    setNeedsDisplay()
  }

  private func select(_ index: UInt32?) {
    active = index
    neighbours = index.map { Set(graph.neighbours(node: $0)) } ?? []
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
    else { target = nil; select(nil); refresh() }
  }

  @objc private func pinch(_ gesture: UIPinchGestureRecognizer) {
    let point = gesture.location(in: self)
    fitting = false
    target = nil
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
      }
      select(held)
      fitting = false
      target = nil
    }
    if gesture.state == .ended || gesture.state == .cancelled {
      held = nil
      select(nil)
    } else if let held {
      let p = world(CGPoint(x: point.x + dragOffset.x, y: point.y + dragOffset.y))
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
    for edge in model.edges { drawEdge(edge, points, context) }
    let font = UIFontMetrics(forTextStyle: .caption1).scaledFont(for:
      UIFont(name: FontFamily.ibmPlexSans.postScriptName(weight: 400), size: 13) ?? .preferredFont(forTextStyle: .caption1))
    for (i, node) in model.nodes.enumerated() {
      drawNode(node, index: UInt32(i), at: points[i], context: context)
    }
    context.setAlpha(1)
    drawLabels(points, font)

  }

  private func drawEdge(_ edge: GraphEdge, _ points: [CGPoint], _ context: CGContext) {
    let linked = active == edge.source || active == edge.target
    context.setAlpha(active == nil || linked ? 1 : 0.16)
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
    let visible = active == nil || focus || neighbours.contains(index)
    context.setAlpha(visible ? 1 : 0.2)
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
    let overview = labels.isEmpty && active == nil
    for i in model.nodes.indices {
      let index = UInt32(i)
      guard bounds.contains(points[i]), overview || labels.contains(index),
        active == nil || active == index || neighbours.contains(index) else { continue }
      let node = model.nodes[i]
      let text = node.label as NSString
      let size = text.size(withAttributes: attributes)
      let x = max(0, min(bounds.width - size.width, points[i].x - size.width / 2))
      let y = points[i].y + max(4, CGFloat(node.radius) * zoom) + 2
      let box = CGRect(origin: CGPoint(x: x, y: y), size: size)
      if overview {
        guard box.maxY <= bounds.height, !occupied.contains(where: { $0.intersects(box) }) else { continue }
        occupied.append(box.insetBy(dx: -4, dy: -2))
      }
      text.draw(at: box.origin, withAttributes: attributes)
    }
  }
}
