import SwiftUI
import simd

struct BaseGraph: View {
  let graph: MobileGraph
  @Environment(Vault.self) private var vault
  @Environment(\.colors) private var colors
  @Environment(\.horizontalSizeClass) private var horizontal
  @Environment(\.verticalSizeClass) private var vertical
  @Environment(\.accessibilityReduceMotion) private var reduced
  @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
  @Environment(\.scenePhase) private var phase
  @State private var scene = GraphScene()
  @State private var expanded = false
  @State private var legendSize = CGSize.zero

  var body: some View {
    GeometryReader { geo in
      let size = geo.size
      let legendWidth = min(Tokens.measure / 3, size.width / 2)
      let edge = horizontal == .compact ? Tokens.space6 : 0
      let active = phase == .active && !vault.drawer && !voiceOver
      Group {
        if let model = scene.model {
          if model.nodes.isEmpty {
            Text(text(key: .noMatchingFiles)).padding(Tokens.space4)
          } else if voiceOver {
            List(model.nodes, id: \.path) { node in
              Button(node.label) { open(node) }.accessibilityHint(node.path)
                .listRowBackground(Color(rgba: colors.surface))
            }.listStyle(.plain).scrollContentBackground(.hidden)
          } else {
            ZStack(alignment: .topTrailing) {
              let frame = scene.frame
              let legend = CGRect(
                x: size.width - legendSize.width, y: 0, width: legendSize.width,
                height: legendSize.height)
              Canvas(rendersAsynchronously: true) { context, size in
                frame.draw(model, in: &context, size: size, colors: colors, legend: legend)
              }
              .accessibilityHidden(true)
              GraphTouches(scene: scene, edge: edge, open: open)
              if !model.legend.isEmpty || !model.summaries.isEmpty {
                key(model, size: size)
                  .onGeometryChange(for: CGSize.self) {
                    $0.size
                  } action: {
                    legendSize = $0
                    scene.legend = $0
                  }
                  .frame(maxWidth: legendWidth, alignment: .trailing)
              }
            }
            .clipped()
            .preference(
              key: FixedColumnFrame.self,
              value: geo.frame(in: .global).divided(atDistance: edge, from: .minXEdge).remainder
            )
            .toolbar {
              ToolbarItem(placement: .bottomBar) {
                Button(action: scene.fit) { commandLabel(.fitGraph, "maximize") }
              }
            }
            .focusedSceneValue(\.zoomGraph, KeyboardAction { factor in
              let center = Vector(Float(size.width), Float(size.height)) / 2
              if factor == 0 { scene.fit() }
              else { scene.transform(from: center, to: center, scale: factor) }
            })
            .onChange(of: size, initial: true) { scene.resize(size) }
            .onChange(of: reduced, initial: true) { scene.reduceMotion = reduced }
            .onChange(of: active, initial: true) { scene.play(active) }
            .onDisappear { scene.play(false) }
          }
        } else {
          ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
      }
      .onChange(of: horizontal == .compact || vertical == .compact, initial: true) { _, phone in
        expanded = !phone
      }
    }
    .task {
      let path = (vault.forward.last ?? vault.history.last)?.path
      await scene.load(graph, current: path)
    }
  }

  private func open(_ node: GraphNode) {
    if let entry = vault.entries.first(where: { $0.path.utf8.elementsEqual(node.path.utf8) }),
      entry.canOpen
    {
      vault.select(entry)
    } else {
      vault.error = text(key: .graphOpenFailed)
    }
  }

  private func key(_ model: GraphModel, size: CGSize) -> some View {
    let legendHeight = min(Tokens.rowIos * 6, size.height / 2)
    return VStack(alignment: .leading, spacing: Tokens.space1) {
      Button {
        expanded.toggle()
      } label: {
        HStack(spacing: Tokens.space2) {
          Text(text(key: .legend))
          Pixel(expanded ? "chevron-up" : "chevron-down", Tokens.iconSm)
        }.frame(minHeight: Tokens.rowIos)
      }.buttonStyle(.plain)
      if expanded {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space1) {
            ForEach(model.legend.indices, id: \.self) { i in
              let item = model.legend[i]
              HStack(spacing: Tokens.space2) {
                Circle().fill(Color(rgba: item.color ?? colors.accent))
                  .frame(width: Tokens.space2, height: Tokens.space2)
                Text(item.name)
              }
            }
            ForEach(model.summaries.indices, id: \.self) { i in
              Text(model.summaries[i]).foregroundStyle(Color(rgba: colors.textMuted))
            }
          }
        }
        .frame(maxHeight: legendHeight, alignment: .top)
        .fixedSize(horizontal: false, vertical: true)
      }
    }
    .font(Face.plex.font(Tokens.iconSm, style: .caption))
    .fixedSize(horizontal: true, vertical: true)
    .padding(.horizontal, Tokens.space4)
  }
}

private typealias Vector = SIMD2<Float>

extension CGPoint {
  fileprivate var vector: Vector { Vector(Float(x), Float(y)) }
  fileprivate init(_ v: Vector) { self.init(x: CGFloat(v.x), y: CGFloat(v.y)) }
}

extension GraphCamera {
  fileprivate var pan: Vector {
    get { Vector(panX, panY) }
    set {
      panX = newValue.x
      panY = newValue.y
    }
  }

  fileprivate mutating func transform(from: Vector, to: Vector, scale: Float) {
    let world = (from - pan) / zoom
    zoom = min(8, max(min(zoom, 0.02), zoom * scale))
    pan = to - world * zoom
  }
}

private struct GraphPicture {
  var points = [Vector]()
  var camera = GraphCamera(zoom: 1, panX: 0, panY: 0)
  var focus: Int?
  var held = false
  var neighbours = Set<Int>()
  var labels = [Int]()
}

@MainActor @Observable private final class GraphScene {
  var model: GraphModel?
  var frame = GraphPicture()
  var reduceMotion = false {
    didSet { if reduceMotion { stopInertia() } }
  }
  private var graph: MobileGraph?
  private var ranked = [Int]()
  private var current: Int?
  private var size = CGSize.zero
  private var link: CADisplayLink?
  private var busy = false
  private var fitting = true
  private var sleeping = false
  private var dirty = true
  private var camera = GraphCamera(zoom: 1, panX: 0, panY: 0)
  private var velocity = Vector.zero
  private var magnification: Float = 0
  private var anchor = Vector.zero
  private var move: (Int, Vector)?
  var legend = CGSize.zero { didSet { refresh() } }
  var pinned: Int? { didSet { refresh() } }
  var held: Int? { didSet { refresh() } }

  func load(_ graph: MobileGraph, current path: String?) async {
    guard self.graph == nil else { return }
    let (model, ranked, current) = await Task.detached {
      let model = graph.model()
      let ranked = model.nodes.indices.sorted { model.nodes[$0].radius > model.nodes[$1].radius }
      let current = path.flatMap { path in
        model.nodes.firstIndex { $0.path.utf8.elementsEqual(path.utf8) }
      }
      return (model, ranked, current)
    }.value
    guard !Task.isCancelled else { return }
    self.graph = graph
    self.current = current
    self.ranked = ranked
    self.model = model
  }

  func play(_ active: Bool) {
    link?.invalidate()
    link = nil
    stopInertia()
    pinned = nil
    held = nil
    guard active else { return }
    let link = CADisplayLink(target: self, selector: #selector(step))
    link.add(to: .main, forMode: .common)
    self.link = link
  }

  func resize(_ size: CGSize) {
    self.size = size
    fit()
  }

  func fit() {
    stopInertia()
    fitting = true
    refresh()
  }

  private func refresh() {
    dirty = true
    link?.isPaused = false
  }

  func stopInertia() {
    velocity = .zero
    magnification = 0
  }

  func coast(_ velocity: Vector, scale: Float, around point: Vector) {
    guard !reduceMotion else { return }
    self.velocity = velocity
    magnification = min(4, max(-4, scale))
    anchor = point
    refresh()
  }

  func transform(from: Vector, to: Vector, scale: Float) {
    fitting = false
    camera.transform(from: from - center, to: to - center, scale: scale)
    refresh()
  }

  private var center: Vector { Vector(Float(size.width), Float(size.height)) / 2 }

  func drag(_ index: Int, to point: Vector) {
    fitting = false
    move = (index, (point - center - camera.pan) / camera.zoom)
    refresh()
  }

  // Test against the displayed positions, with finger-sized targets even at fit zoom.
  func hit(_ point: Vector) -> Int? {
    guard let model else { return nil }
    var closest: Int?
    var best = Float.infinity
    for (i, world) in frame.points.enumerated() {
      let d = world * frame.camera.zoom + frame.camera.pan + center - point
      let distance = simd_length_squared(d)
      let radius = max(Float(Tokens.rowIos / 2), model.nodes[i].radius * frame.camera.zoom)
      if distance <= radius * radius && distance < best {
        closest = i
        best = distance
      }
    }
    return closest
  }

  @objc private func step(_ link: CADisplayLink) {
    guard let graph, size.width > 0, size.height > 0 else { return }
    if simd_length_squared(velocity) > 16 || abs(magnification) > 0.02 {
      let dt = Float(link.targetTimestamp - link.timestamp)
      let next = anchor + velocity * dt
      transform(from: anchor, to: next, scale: exp(magnification * dt))
      anchor = next
      velocity *= exp(-6 * dt)
      magnification *= exp(-9 * dt)
    }
    guard !busy else { return }
    if !dirty && sleeping {
      link.isPaused = true
      return
    }
    busy = true
    dirty = false
    let movement = move
    move = nil
    let width = Float(size.width)
    let height = Float(size.height)
    let focus = held ?? current
    let budget: UInt32 = sleeping && movement == nil ? 0 : 4000
    let pinned = pinned.map(UInt32.init)
    let pressed = held != nil
    let job = Task.detached(priority: .userInitiated) {
      [camera, fitting, ranked, reduceMotion, legend] in
      if let (index, position) = movement {
        _ = graph.moveNode(node: UInt32(index), x: position.x, y: position.y)
      }
      let next = graph.advance(budgetMicros: budget, pinned: pinned)
      var picture = GraphPicture()
      picture.points = next.positions.withUnsafeBytes { bytes in
        stride(from: 0, to: bytes.count, by: MemoryLayout<Vector>.stride).map {
          bytes.loadUnaligned(fromByteOffset: $0, as: Vector.self)
        }
      }
      picture.camera = camera
      if fitting {
        picture.camera = graph.fit(width: width, height: height)
        if legend != .zero {
          let inset = Vector(Float(legend.width), Float(legend.height))
          let corner = Vector(width, height) / 2 - inset - Float(Tokens.space4)
          let overlaps = picture.points.contains { point in
            let p = point * picture.camera.zoom + picture.camera.pan
            return p.x > corner.x && p.y < -corner.y
          }
          if overlaps {
            var left = graph.fit(width: width - inset.x, height: height)
            var below = graph.fit(width: width, height: height - inset.y)
            left.panX -= inset.x / 2
            below.panY += inset.y / 2
            picture.camera = left.zoom > below.zoom ? left : below
          }
        }
      }
      picture.focus = focus
      picture.held = pressed
      if let focus {
        picture.neighbours = Set(graph.neighbours(node: UInt32(focus)).map(Int.init))
        picture.labels.append(focus)
        picture.labels += picture.neighbours.sorted()
      }
      let visible = graph.labels(
        camera: picture.camera, width: width, height: height,
        focused: nil)
      // A fitted camera is below the core's all-label threshold. Keep landmarks visible.
      let count = min(ranked.count, Int(width * height * min(picture.camera.zoom, 2) / 14000))
      let candidates = visible.isEmpty ? Array(ranked.prefix(count)) : visible.map(Int.init)
      picture.labels += candidates.filter { $0 != focus && !picture.neighbours.contains($0) }
      return (picture, next.settled || reduceMotion)
    }
    Task {
      let (picture, settled) = await job.value
      busy = false
      sleeping = settled
      if fitting { camera = picture.camera }
      if self.link != nil { frame = picture }
    }
  }
}

private struct GraphTouches: UIViewRepresentable {
  let scene: GraphScene
  let edge: CGFloat
  let open: (GraphNode) -> Void

  func makeUIView(context: Context) -> Surface {
    let view = Surface()
    view.isMultipleTouchEnabled = true
    return view
  }

  func updateUIView(_ view: Surface, context: Context) { view.input = self }

  final class Surface: UIView {
    var input: GraphTouches!
    private var fingers = Set<UITouch>()
    private var point = Vector.zero
    private var span: Float = 0
    private var speed = Vector.zero
    private var zoomSpeed: Float = 0
    private var time: TimeInterval = 0
    private var moved = false
    private var press: Task<Void, Never>?

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
      point.x >= input.edge && super.point(inside: point, with: event)
    }

    private func sample() -> (Vector, Float) {
      guard let first = fingers.first else { return (.zero, 0) }
      let a = first.location(in: self).vector
      guard fingers.count == 2, let other = fingers.dropFirst().first else { return (a, 0) }
      let b = other.location(in: self).vector
      return ((a + b) / 2, max(1, simd_distance(a, b)))
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
      let scene = input.scene
      scene.stopInertia()
      fingers.formUnion(touches)
      press?.cancel()
      (point, span) = sample()
      time = event?.timestamp ?? 0
      speed = .zero
      zoomSpeed = 0
      moved = fingers.count > 1
      scene.held = nil
      scene.pinned = moved ? nil : scene.hit(point)
      if let node = scene.pinned {
        press = Task { [weak self] in
          try? await Task.sleep(for: .milliseconds(400))
          guard !Task.isCancelled, self?.window != nil else { return }
          scene.held = node
          UIImpactFeedbackGenerator(style: .light).impactOccurred()
        }
      }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
      guard !fingers.isEmpty, fingers.count <= 2 else { return }
      let (next, distance) = sample()
      guard moved || simd_distance(next, point) > Float(Tokens.space2) else { return }
      press?.cancel()
      moved = true
      let scene = input.scene
      let now = event?.timestamp ?? 0
      let dt = max(0.004, Float(now - time))
      if dt > 0.09 {
        speed = .zero
        zoomSpeed = 0
      }
      if let index = scene.pinned {
        scene.drag(index, to: next)
      } else {
        let scale = span > 0 ? distance / span : 1
        scene.transform(from: point, to: next, scale: scale)
        speed = speed * 0.6 + (next - point) * (0.4 / dt)
        zoomSpeed = zoomSpeed * 0.6 + log(scale) * (0.4 / dt)
      }
      time = now
      point = next
      span = distance
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
      press?.cancel()
      fingers.subtract(touches)
      if !fingers.isEmpty {
        (point, span) = sample()
        return
      }
      let scene = input.scene
      if let node = scene.pinned {
        if !moved, scene.held == nil, let model = scene.model { input.open(model.nodes[node]) }
      } else if moved, (event?.timestamp ?? 0) - time < 0.09 {
        scene.coast(speed, scale: zoomSpeed, around: point)
      }
      scene.pinned = nil
      scene.held = nil
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
      press?.cancel()
      fingers.removeAll()
      input.scene.pinned = nil
      input.scene.held = nil
    }
  }
}

extension GraphPicture {
  fileprivate func draw(
    _ model: GraphModel, in context: inout GraphicsContext, size: CGSize,
    colors: Palette, legend: CGRect
  ) {
    guard !points.isEmpty else { return }
    let viewport = CGRect(origin: .zero, size: size)
    if !legend.isEmpty {
      var visible = Path(viewport)
      visible.addRect(legend)
      context.clip(to: visible, style: FillStyle(eoFill: true))
    }
    let offset = Vector(Float(size.width), Float(size.height)) / 2 + camera.pan
    let centers = points.map { $0 * camera.zoom + offset }
    let radii = model.nodes.enumerated().map { i, node in
      max(1, node.radius * camera.zoom * (held && i == focus ? node.hoverSize : 1))
    }

    let styles = [model.stroke, model.outgoing, model.incoming, model.both]
    var lines = styles.map { _ in Path() }
    var heads = styles.map { _ in Path() }
    for edge in model.edges {
      let a = Int(edge.source)
      let b = Int(edge.target)
      let start = centers[a]
      let end = centers[b]
      let incident = a == focus || b == focus
      let i = incident ? (edge.reciprocal ? 3 : a == focus ? 1 : 2) : 0
      lines[i].move(to: CGPoint(start))
      lines[i].addLine(to: CGPoint(end))
      if model.arrow {
        let length = simd_distance(start, end)
        guard length > radii[a] + radii[b] else { continue }
        let unit = (end - start) / length
        let tip = end - unit * radii[b]
        let extent = min(10, max(3, 6 * camera.zoom))
        let base = tip - unit * extent
        let wing = Vector(-unit.y, unit.x) * (extent * 0.55)
        heads[i].move(to: CGPoint(tip))
        heads[i].addLine(to: CGPoint(base + wing))
        heads[i].addLine(to: CGPoint(base - wing))
        heads[i].closeSubpath()
      }
    }
    for (i, style) in styles.enumerated() where !lines[i].isEmpty {
      let color =
        style.color.map(Color.init(rgba:))
        ?? (i == 0 ? Color(rgba: colors.border).opacity(0.65) : Color(rgba: colors.accent))
      let ink = GraphicsContext.Shading.color(color.opacity(i == 0 && focus != nil ? 0.16 : 1))
      context.stroke(lines[i], with: ink, lineWidth: CGFloat(max(0.35, style.width * camera.zoom)))
      if model.arrow { context.fill(heads[i], with: ink) }
    }

    var obstacles = [CGRect]()
    var fills = [UInt32: Path]()
    var borders = [GraphStroke: Path]()
    for (i, node) in model.nodes.enumerated() {
      let r = CGFloat(radii[i])
      let p = CGPoint(centers[i])
      let rect = CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)
      guard viewport.intersects(rect) else { continue }
      obstacles.append(rect)
      let pressed = held && i == focus
      let base = node.color ?? (node.orphan ? colors.textMuted : colors.accent)
      let color = pressed ? node.hoverColor ?? base : base
      let border = pressed ? node.hoverBorder : node.border
      if focus != nil && i != focus && !neighbours.contains(i) {
        context.opacity = 0.2
        let dot = Path(ellipseIn: rect)
        context.fill(dot, with: .color(Color(rgba: color)))
        if border.width > 0 {
          context.stroke(
            dot, with: .color(Color(rgba: border.color ?? colors.border)),
            lineWidth: CGFloat(border.width * camera.zoom))
        }
        context.opacity = 1
      } else {
        fills[color, default: Path()].addEllipse(in: rect)
        if border.width > 0 {
          borders[border, default: Path()].addEllipse(in: rect)
        }
      }
      if i == focus {
        let gap = Tokens.space1
        context.stroke(
          Path(ellipseIn: rect.insetBy(dx: -gap, dy: -gap)),
          with: .color(Color(rgba: colors.accent)), lineWidth: Tokens.borderWidth)
      }
    }
    for (color, path) in fills { context.fill(path, with: .color(Color(rgba: color))) }
    for (style, path) in borders {
      context.stroke(
        path, with: .color(Color(rgba: style.color ?? colors.border)),
        lineWidth: CGFloat(style.width * camera.zoom))
    }

    let font = Face.plex.font(Tokens.space3, style: .caption)
    for i in labels {
      let p = CGPoint(centers[i])
      guard viewport.contains(p) else { continue }
      let ink = Color(rgba: i == focus ? colors.text : colors.textMuted)
      let label = context.resolve(Text(model.nodes[i].label).font(font).foregroundColor(ink))
      let measured = label.measure(in: size)
      let gap = CGFloat(radii[i]) + (i == focus ? Tokens.space2 : Tokens.space1)
      let x = min(max(p.x - measured.width / 2, 0), size.width - measured.width)
      let below = CGRect(origin: CGPoint(x: x, y: p.y + gap), size: measured)
      let above = below.offsetBy(dx: 0, dy: -2 * gap - measured.height)
      var options = [below, above]
      if i == focus || neighbours.contains(i) {
        let y = p.y - measured.height / 2
        options.append(CGRect(origin: CGPoint(x: p.x + gap, y: y), size: measured))
        options.append(CGRect(origin: CGPoint(x: p.x - gap - measured.width, y: y), size: measured))
      }
      let available = options.filter { viewport.contains($0) && !legend.intersects($0) }
      let vacant = available.first { candidate in
        !obstacles.contains { $0.intersects(candidate) }
      }
      guard let rect = vacant ?? (i == focus ? available.first : nil) else { continue }
      obstacles.append(rect.insetBy(dx: -Tokens.spaceHalf, dy: -Tokens.spaceHalf))
      context.opacity = focus == nil || i == focus || neighbours.contains(i) ? 1 : 0.2
      context.draw(label, in: rect)
    }
  }
}
