import SwiftUI

extension GraphRgba {
  fileprivate var color: Color {
    Color(.sRGB, red: Double(red), green: Double(green), blue: Double(blue), opacity: Double(alpha))
  }
}

struct BaseGraphView: View {
  let model: AppModel
  @Bindable var state: BasePresentation
  let scene: GraphScene
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    ZStack(alignment: .bottom) {
      GraphDrawing(scene: scene).accessibilityHidden(true)
      GraphInput(scene: scene) { file in Task { await model.navigate(file, via: .follow) } }
      if !scene.panning && !scene.data.legend.isEmpty {
        TodoWrap(spacing: 4) {
          ForEach(scene.data.legend.indices, id: \.self) { i in
            let entry = scene.data.legend[i]
            HStack(spacing: 4) {
              Circle().fill(entry.color?.color ?? Color(uiColor: Theme.primary))
                .frame(width: 8, height: 8)
              Text(entry.name).font(.caption).foregroundStyle(Theme.muted)
            }.padding(.horizontal, 6).padding(.vertical, 3)
              .background(Theme.canvas, in: Capsule())
              .overlay { Capsule().strokeBorder(Theme.border) }
          }
        }.padding(8).allowsHitTesting(false)
      }
    }.clipped()
      .sheet(isPresented: $state.findNode) {
        GraphFind(nodes: scene.data.nodes) { index in
          state.findNode = false
          scene.find(index, animated: !reduceMotion)
        }.presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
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
          .accessibilityIdentifier("graph.result." + nodes[i].path)
      }.listStyle(.plain)
    }.onAppear { focused = true }
  }
}

private struct GraphDrawing: View {
  let scene: GraphScene

  var body: some View {
    let camera = scene.camera
    let size = scene.viewport
    let centers = scene.positions.map { camera.screen($0.cg, in: size) }
    let radii = centers.indices.map(scene.radius)
    let selected = scene.selected
    let focus = scene.focus
    let directions = scene.directions
    let data = scene.data
    let labels = scene.simulation.labelNodes(
      camera: scene.rustCamera,
      viewport: GraphPoint(x: Float(size.width), y: Float(size.height)),
      selected: selected.map(UInt32.init))
    Canvas { context, _ in
      // Batch each edge style into one stroke regardless of the graph's edge count.
      var lines = Array(repeating: Path(), count: 4)
      var arrows = Array(repeating: Path(), count: 4)
      for (i, edge) in data.edges.enumerated() {
        let start = centers[Int(edge.source)]
        let end = centers[Int(edge.target)]
        let group: Int =
          switch directions[i] {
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
          var arrow = Path()
          arrow.move(to: .zero)
          arrow.addLine(to: CGPoint(x: -length, y: length * 0.55))
          arrow.addLine(to: CGPoint(x: -length, y: -length * 0.55))
          arrow.closeSubpath()
          arrows[group].addPath(arrow, transform: transform)
        }
      }
      for (i, style) in [data.edge, data.outgoing, data.incoming, data.both].enumerated() {
        let fallback = i == 0 ? Theme.border.opacity(0.65) : Color(uiColor: Theme.info)
        let color = (style.color?.color ?? fallback).opacity(selected != nil && i == 0 ? 0.16 : 1)
        context.stroke(
          lines[i], with: .color(color), lineWidth: max(0.35, CGFloat(style.width) * camera.zoom))
        if data.arrow { context.fill(arrows[i], with: .color(color)) }
      }
      for (i, node) in data.nodes.enumerated() {
        let active = selected == i
        let color =
          active
          ? (node.hoverColor?.color ?? Color(uiColor: Theme.info))
          : (node.color?.color ?? (node.orphan ? Theme.muted : Color(uiColor: Theme.primary)))
        let border = (active ? node.hoverBorderColor : node.borderColor)?.color ?? color
        let width = CGFloat(active ? node.hoverBorderWidth : node.borderWidth)
        let alpha = focus?.includedNodes[i] == false ? 0.16 : 1.0
        let r = radii[i]
        let circle = Path(
          ellipseIn: CGRect(x: centers[i].x - r, y: centers[i].y - r, width: 2 * r, height: 2 * r))
        context.fill(circle, with: .color(color.opacity(alpha)))
        if width > 0 {
          context.stroke(
            circle, with: .color(border.opacity(alpha)), lineWidth: max(0.35, width * camera.zoom))
        }
      }
      for id in labels {
        let i = Int(id)
        let location = CGPoint(x: centers[i].x, y: centers[i].y + radii[i] + 6)
        let ink = Theme.ink.opacity(focus?.includedNodes[i] == false ? 0.16 : 1)
        context.draw(
          Text(data.nodes[i].label).font(.caption).foregroundStyle(ink), at: location, anchor: .top)
      }
    }
  }
}
