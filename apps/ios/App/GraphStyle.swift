import SwiftUI
import simd

enum GraphSelection: Equatable {
  case all, node(UInt32), group(UInt32), matches(Set<UInt32>)

  var isGroup: Bool {
    if case .group = self { return true }
    return false
  }
}

func graphColor(_ rgba: UInt32?, _ fallback: Color) -> UIColor {
  guard let rgba else { return UIColor(fallback) }
  let channel = { (shift: UInt32) in CGFloat(rgba >> shift & 0xff) / 255 }
  return UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
}

typealias GraphRGBA = SIMD4<Float>

extension UIColor {
  func graphRGBA(_ traits: UITraitCollection) -> GraphRGBA {
    var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
    resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: &a)
    return GraphRGBA(Float(r), Float(g), Float(b), Float(a))
  }

  convenience init(graph c: GraphRGBA) {
    self.init(red: CGFloat(c.x), green: CGFloat(c.y), blue: CGFloat(c.z), alpha: CGFloat(c.w))
  }
}

struct GraphDot {
  let color: GraphRGBA
  let border: GraphRGBA
  let highlight, highlightBorder: GraphRGBA
  let size: Float
  let width: Float
  let delay: Float
  let hover: Float
  let highlightWidth: Float

  func radius(_ scale: Float, focus: Float) -> Float {
    max(0.75, size * scale * (1 + (hover - 1) * focus))
  }
}

struct GraphInk {
  let color: GraphRGBA
  let width: Float
}

struct GraphStyle {
  let dots: [GraphDot]
  let outgoing, incoming, both: GraphInk
  let edge: GraphRGBA
  let width: Float
  let customEdge: Bool

  init(_ graph: GraphEngine, _ traits: UITraitCollection) {
    let model = graph.model
    let node = UIColor(Colors.graphNode).graphRGBA(traits)
    let accent = UIColor(Colors.accent).graphRGBA(traits)
    func color(_ value: UInt32?, _ fallback: GraphRGBA) -> GraphRGBA {
      value.map { graphColor($0, .clear).graphRGBA(traits) } ?? fallback
    }
    func ink(_ stroke: GraphStroke) -> GraphInk {
      let inherited = model.edgeWidth == nil && stroke.width == model.stroke.width
      return GraphInk(color: color(stroke.color, accent), width: inherited ? 0.4 : stroke.width)
    }
    outgoing = ink(model.outgoing)
    incoming = ink(model.incoming)
    both = ink(model.both)
    customEdge = model.stroke.color != nil
    width = model.edgeWidth ?? 0.4
    let dark = traits.userInterfaceStyle == .dark
    let line = dark ? GraphRGBA(1, 1, 1, 41 / 236) : GraphRGBA(0, 0, 0, 36 / 249)
    edge = color(model.stroke.color, line)
    dots = model.nodes.enumerated().map { i, n in
      let fill = color(n.color, n.orphan ? node : accent), highlight = color(n.hoverColor, accent)
      return GraphDot(color: fill, border: color(n.border.color, fill),
        highlight: highlight, highlightBorder: color(n.hoverBorder.color, highlight),
        size: n.displayRadius, width: n.border.width, delay: 0.24 / Float(1 + graph.degree[i]),
        hover: n.hoverSize, highlightWidth: n.hoverBorder.width)
    }
  }

  func highlight(_ edge: GraphEdge, source: UInt32?) -> GraphInk {
    if edge.reciprocal { return both }
    return edge.source == source ? outgoing : incoming
  }

  func density(_ count: Int, zoom: Float) -> Float {
    guard !customEdge, count >= 1000 else { return 1 }
    return min(1, max(0.24, zoom * sqrt(10000 / Float(count)) / 0.16))
  }
}

struct GraphLight {
  // Start and end (opacity, accent) pairs. The GPU mixes these even on interrupted fades.
  private(set) var nodes: [SIMD4<Float>] = []
  private(set) var edges: [SIMD4<Float>] = []
  private(set) var focus: UInt32?
  private(set) var lastFocus: UInt32?
  private(set) var neighbours = Set<Int>()
  private var choice = GraphSelection.all
  private var start: Double = 0
  private var duration: Double = 0
  private(set) var fraction: Float = 1

  init(_ model: GraphModel) {
    nodes = Array(repeating: SIMD4(1, 0, 1, 0), count: model.nodes.count)
    edges = Array(repeating: SIMD4(1, 0, 1, 0), count: model.edges.count)
  }

  private mutating func visibility(_ selection: GraphSelection, _ model: GraphModel) -> Set<UInt32>? {
    focus = nil
    neighbours.removeAll(keepingCapacity: true)
    var visible: Set<UInt32>?
    switch selection {
    case .all: break
    case .node(let i):
      focus = i
      lastFocus = i
      for edge in model.edges {
        if edge.source == i { neighbours.insert(Int(edge.target)) }
        if edge.target == i { neighbours.insert(Int(edge.source)) }
      }
      visible = Set(neighbours.map(UInt32.init)).union([i])
    case .group(let group):
      visible = Set(model.nodes.indices.filter { model.nodes[$0].classIndex == group }.map(UInt32.init))
    case .matches(let indices): visible = indices
    }
    return visible
  }

  mutating func fade(to selection: GraphSelection, model: GraphModel) -> Bool {
    guard choice != selection else { return false }
    choice = selection
    let visible = visibility(selection, model)
    func lit(_ i: UInt32) -> Bool { visible?.contains(i) ?? true }
    let progress = fraction
    func fade(_ old: SIMD4<Float>, _ lit: Bool, _ accent: Bool) -> SIMD4<Float> {
      SIMD4(old.x + (old.z - old.x) * progress, old.y + (old.w - old.y) * progress, lit ? 1 : 0.22, accent ? 1 : 0)
    }
    for i in nodes.indices { nodes[i] = fade(nodes[i], lit(UInt32(i)), focus == UInt32(i)) }
    for (i, edge) in model.edges.enumerated() {
      let linked = focus == edge.source || focus == edge.target
      edges[i] = fade(edges[i], linked || (focus == nil && lit(edge.source) && lit(edge.target)), linked)
    }
    start = CACurrentMediaTime()
    duration = selection == .all ? 0.4 : 0.25
    fraction = 0
    return true
  }

  mutating func advance(_ time: Double, reduced: Bool) {
    fraction = reduced ? 1 : Float(min(1, max(0, (time - start) / max(duration, 0.001))))
  }

  func value(_ pair: SIMD4<Float>) -> GraphPoint {
    GraphPoint(pair.x + (pair.z - pair.x) * fraction, pair.y + (pair.w - pair.y) * fraction)
  }
}
