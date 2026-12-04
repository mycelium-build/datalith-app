import SwiftUI

extension GraphRgba {
  var uiColor: UIColor {
    UIColor(red: CGFloat(red), green: CGFloat(green), blue: CGFloat(blue), alpha: CGFloat(alpha))
  }
}

/// A Base's graph view, read by the old namespace until S7: its scene, and the Find sheet.
@Observable @MainActor
final class GraphPresentation {
  var graph: GraphScene?
  var findNode = false
  /// The view the scene was laid out for.
  @ObservationIgnored private var loaded: (path: String, view: String)?

  /// Lays out `view` of the Base `path`, unless it is the one shown.
  func load(_ service: VaultService, path: String, view: String) async {
    guard loaded?.path != path || loaded?.view != view else { return }
    loaded = (path, view)
    graph = nil
    guard let source = try? await service.graph(path, view: view) else { return }
    guard loaded?.path == path, loaded?.view == view else { return }
    graph = GraphScene(source: source, data: source.data())
  }
}

struct BaseGraphView: View {
  let model: AppModel
  @Bindable var state: GraphPresentation
  let scene: GraphScene
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    VStack(spacing: 0) {
      GraphInput(scene: scene) { file in model.openBaseRow(file) }
      if !scene.data.legend.isEmpty {
        TodoWrap(spacing: 4) {
          ForEach(scene.data.legend.indices, id: \.self) { i in
            let entry = scene.data.legend[i]
            HStack(spacing: 4) {
              Circle().fill(Color(uiColor: entry.color?.uiColor ?? Theme.primary))
                .frame(width: 8, height: 8)
              Text(entry.name).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
            }.padding(.horizontal, 6).padding(.vertical, 3)
              .background(Theme.canvas, in: Capsule())
              .overlay { Capsule().strokeBorder(Theme.border) }
          }
        }.padding(8).fixedSize(horizontal: false, vertical: true)
          .opacity(scene.panning ? 0 : 1).allowsHitTesting(false)
      }
    }.clipped()
      .paneSheet(isPresented: $state.findNode) {
        GraphFind(nodes: scene.data.nodes) { index in
          state.findNode = false
          scene.find(index, animated: !reduceMotion)
        }.themedSheet().presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
      }
  }
}

private struct GraphFind: View {
  let nodes: [GraphNode]
  let choose: (Int) -> Void
  @State private var query = ""
  @FocusState private var focused: Bool
  var body: some View {
    VStack(spacing: 0) {
      TextField("Find node", text: $query).textFieldStyle(.roundedBorder)
        .autocorrectionDisabled().textInputAutocapitalization(.never).focused($focused)
        .accessibilityIdentifier("graph.query").padding()
      List(
        nodes.indices.filter { query.isEmpty || nodes[$0].label.localizedStandardContains(query) },
        id: \.self
      ) { i in
        Button(nodes[i].label) { choose(i) }
          .accessibilityIdentifier("graph.result." + nodes[i].path).listRowBackground(Theme.panel)
      }.listStyle(.plain)
    }.onAppear { focused = true }
  }
}

extension GraphScene {
  /// Draw from the same display link that advances the simulation. A second SwiftUI
  /// frame scheduler can coalesce consecutive physics updates on the simulator.
  func draw(in context: CGContext, traits: UITraitCollection) {
    let centers = positions.map { camera.screen($0.cg, in: viewport) }
    let radii = centers.indices.map(radius)
    let lines = (0..<4).map { _ in CGMutablePath() }
    let arrows = (0..<4).map { _ in CGMutablePath() }
    for (i, edge) in data.edges.enumerated() {
      let start = centers[Int(edge.source)]
      let end = centers[Int(edge.target)]
      let group: Int = switch directions[i] {
      case nil: 0
      case .outgoing: 1
      case .incoming: 2
      case .both: 3
      }
      lines[group].move(to: start)
      lines[group].addLine(to: end)
      if data.arrow {
        let angle = atan2(end.y - start.y, end.x - start.x)
        let transform = CGAffineTransform(translationX: end.x, y: end.y).rotated(by: angle)
          .translatedBy(x: -radii[Int(edge.target)], y: 0)
        let length = min(10, max(3, 6 * camera.zoom))
        arrows[group].move(to: .zero, transform: transform)
        arrows[group].addLine(to: CGPoint(x: -length, y: length * 0.55), transform: transform)
        arrows[group].addLine(to: CGPoint(x: -length, y: -length * 0.55), transform: transform)
        arrows[group].closeSubpath()
      }
    }
    for (i, style) in [data.edge, data.outgoing, data.incoming, data.both].enumerated() {
      guard !lines[i].isEmpty else { continue }
      let fallback = i == 0 ? UIColor(Theme.border).withAlphaComponent(0.65) : Theme.info
      let color = style.color?.uiColor ?? fallback.resolvedColor(with: traits)
      context.setAlpha(selected != nil && i == 0 ? 0.16 : 1)
      context.setLineWidth(max(0.35, CGFloat(style.width) * camera.zoom))
      context.setStrokeColor(color.cgColor)
      context.addPath(lines[i])
      context.strokePath()
      if data.arrow {
        context.setFillColor(color.cgColor)
        context.addPath(arrows[i])
        context.fillPath()
      }
    }
    let hover = Theme.info.resolvedColor(with: traits)
    let primary = Theme.primary.resolvedColor(with: traits)
    let muted = UIColor(Theme.muted).resolvedColor(with: traits)
    for (i, node) in data.nodes.enumerated() {
      let active = selected == i
      let color = active ? (node.hoverColor?.uiColor ?? hover)
        : (node.color?.uiColor ?? (node.orphan ? muted : primary))
      let border = (active ? node.hoverBorderColor : node.borderColor)?.uiColor ?? color
      let width = CGFloat(active ? node.hoverBorderWidth : node.borderWidth)
      let r = radii[i]
      let circle = CGRect(x: centers[i].x - r, y: centers[i].y - r, width: 2 * r, height: 2 * r)
      context.setAlpha(focus?.includedNodes[i] == false ? 0.16 : 1)
      context.setFillColor(color.cgColor)
      context.fillEllipse(in: circle)
      if width > 0 {
        context.setStrokeColor(border.cgColor)
        context.setLineWidth(max(0.35, width * camera.zoom))
        context.strokeEllipse(in: circle)
      }
    }
    let labels = simulation.labelNodes(
      camera: rustCamera, viewport: GraphPoint(x: Float(viewport.width), y: Float(viewport.height)),
      selected: selected.map(UInt32.init))
    let attributes: [NSAttributedString.Key: Any] = [
      .font: ThemeFonts.ui(.interface, .caption1, traits: traits),
      .foregroundColor: UIColor(Theme.ink),
    ]
    let viewportBounds = CGRect(origin: .zero, size: viewport)
    let options: NSStringDrawingOptions = [.usesLineFragmentOrigin, .usesFontLeading]
    let candidates = labels.compactMap { id -> GraphLabel? in
      let i = Int(id)
      let label = data.nodes[i].label as NSString
      let center = centers[i]
      guard viewportBounds.contains(center) else { return nil }
      let bounds = label.boundingRect(
        with: CGSize(width: viewport.width, height: .greatestFiniteMagnitude),
        options: options, attributes: attributes, context: nil)
      let width = min(viewport.width, ceil(bounds.width))
      let height = ceil(bounds.height)
      let x = max(0, min(center.x - width / 2, viewport.width - width))
      let below = center.y + radii[i] + 6
      let y = below + height <= viewport.height ? below : max(0, center.y - radii[i] - 6 - height)
      let frame = CGRect(x: x, y: y, width: width, height: height)
      guard viewportBounds.contains(frame), !frame.isEmpty else { return nil }
      let priority: GraphLabel.Priority = selected == i ? .selected
        : (focus?.includedNodes[i] == true ? .neighbour : .other)
      return GraphLabel(node: i, frame: frame, priority: priority, radius: radii[i])
    }
    for label in GraphLabel.visible(candidates) {
      context.setAlpha(focus?.includedNodes[label.node] == false ? 0.16 : 1)
      (data.nodes[label.node].label as NSString).draw(with: label.frame,
                 options: options, attributes: attributes, context: nil)
    }
  }
}
