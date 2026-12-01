import SwiftUI

extension GraphPoint {
  init(_ point: CGPoint) { self.init(x: Float(point.x), y: Float(point.y)) }
  var cg: CGPoint { CGPoint(x: CGFloat(x), y: CGFloat(y)) }
}

@Observable @MainActor
final class GraphScene {
  let data: GraphData
  let simulation: GraphSimulation
  private(set) var positions: [GraphPoint] { didSet { redraw?() } }
  private(set) var selected: Int?
  private(set) var focus: GraphFocus?
  private(set) var directions: [Int: GraphDirection] = [:]
  var camera = GraphTransform() { didSet { redraw?() } }
  var viewport: CGSize = .zero
  var panning = false
  @ObservationIgnored var redraw: (() -> Void)?
  @ObservationIgnored var wake: (() -> Void)?
  private var tracksFit = true
  private var followsSelection = false
  private var flight: (start: GraphTransform, time: CFTimeInterval, index: Int)?

  init(source: GraphSnapshot, data: GraphData) {
    self.data = data
    simulation = source.simulation(seed: 0)
    positions = simulation.positions()
  }

  var rustCamera: GraphCamera {
    GraphCamera(pan: GraphPoint(camera.pan), zoom: Float(camera.zoom))
  }

  func resize(_ size: CGSize) {
    guard viewport != size else { return }
    viewport = size
    if tracksFit { fit() }
  }

  func fit() {
    flight = nil
    tracksFit = true
    followsSelection = false
    let fit = simulation.fit(
      viewport: GraphPoint(x: Float(viewport.width), y: Float(viewport.height)))
    camera = GraphTransform(pan: fit.pan.cg, zoom: CGFloat(fit.zoom))
  }

  func beginInteraction() {
    tracksFit = false
    followsSelection = false
    flight = nil
  }

  func select(_ index: Int?) {
    defer { redraw?() }
    selected = index
    focus = index.map { simulation.focus(selected: UInt32($0)) }
    directions = Dictionary(
      uniqueKeysWithValues: (focus?.incidentEdges ?? []).map {
        (Int($0.edge), $0.direction)
      })
  }

  func find(_ index: Int, animated: Bool) {
    beginInteraction()
    select(index)
    followsSelection = true
    if animated {
      flight = (camera, CACurrentMediaTime(), index)
      wake?()
    } else {
      camera = centered(on: index, zoom: max(2.5, camera.zoom))
    }
  }

  private func centered(on index: Int, zoom: CGFloat) -> GraphTransform {
    .anchored(
      positions[index].cg, at: CGPoint(x: viewport.width / 2, y: viewport.height / 2),
      zoom: zoom, in: viewport)
  }

  func tick(dt: TimeInterval, time: CFTimeInterval) -> Bool {
    let active = simulation.step(dt: dt)
    positions = simulation.positions()
    if let flight {
      let t = min(1, max(0, (time - flight.time) / 0.32))
      let fraction = CGFloat(t * t * (3 - 2 * t))
      let goal = centered(on: flight.index, zoom: max(2.5, flight.start.zoom))
      func ease(_ from: CGFloat, _ to: CGFloat) -> CGFloat { from + (to - from) * fraction }
      camera = GraphTransform(
        pan: CGPoint(
          x: ease(flight.start.pan.x, goal.pan.x),
          y: ease(flight.start.pan.y, goal.pan.y)),
        zoom: ease(flight.start.zoom, goal.zoom))
      if t >= 1 { self.flight = nil }
    } else if followsSelection, let selected {
      // The physics simulation can still move the node after the camera flight ends.
      camera = centered(on: selected, zoom: camera.zoom)
    }
    return active || flight != nil
  }

  func radius(_ index: Int) -> CGFloat {
    let node = data.nodes[index]
    let scale: CGFloat = selected == index ? 1.25 : 1
    return max(1, CGFloat(node.radius) * scale * camera.zoom)
  }

  func hitFrame(_ index: Int) -> CGRect {
    GraphTransform.hitFrame(
      center: camera.screen(positions[index].cg, in: viewport),
      radius: radius(index))
  }

  func hit(_ point: CGPoint) -> Int? {
    if let exact = simulation.hitTest(world: GraphPoint(camera.world(point, in: viewport))) {
      return Int(exact)
    }
    return GraphTransform.nearest(to: point, count: positions.count, frameAt: hitFrame)
  }

  func drag(_ index: Int, to point: CGPoint) {
    simulation.pin(node: UInt32(index))
    simulation.drag(position: GraphPoint(camera.world(point, in: viewport)))
    positions = simulation.positions()
    wake?()
  }

  func release() {
    simulation.pin(node: nil)
    simulation.reheat()
    wake?()
  }
}
