import Foundation
import Testing

@testable import DatalithDuo

@Test func graphInterpolatesWithoutExtrapolatingOrLosingTheLastStep() {
  let a = [GraphPoint(2, 4)], b = [GraphPoint(8, -4)]
  var points = [GraphPoint]()
  let step = GraphStep(previous: a, current: b, time: 0, number: 2, settled: false)
  step.sample(at: -1, into: &points)
  #expect(points == a)
  step.sample(at: 1.0 / 120, into: &points)
  #expect(points == [GraphPoint(5, 0)])
  step.sample(at: 0.1, into: &points)
  #expect(points == b)
  GraphStep(previous: a, current: b, time: 1, number: 3, settled: true).sample(at: 1, into: &points)
  #expect(points == b)
}

@Test func graphFramesLinksThenIncludesOrphansAndKeepsThePinchAnchor() {
  let area = CGRect(x: 0, y: 20, width: 332, height: 600)
  let points = [GraphPoint(-150, 0), GraphPoint(150, 0), GraphPoint(900, 0)]
  let view = GraphViewpoint.fit(points, indices: [0, 1], in: area)
  #expect(view.zoom == 1)
  #expect(view.center == GraphPoint(166, 320))
  let full = GraphViewpoint.fit(points, indices: [0, 1, 2], in: area)
  #expect(full.zoom < view.zoom)
  #expect(view.opening(includingAll: full) == view)
  let close = GraphViewpoint(zoom: 0.85, center: .zero)
  #expect(view.opening(includingAll: close) == close)
  #expect(abs(full.screen(points[2]).x - 316) < 0.001)
  let finger = GraphPoint(90, 280), anchor = view.world(finger)
  let zoomed = view.anchored(at: finger, world: anchor, factor: 2)
  #expect(zoomed.screen(anchor) == finger)
  #expect(zoomed.anchored(at: finger, world: anchor, factor: 1.1).screen(anchor) == finger)
}

@Test func graphNameReversesItsFadeContinuouslyAndHonorsReducedMotion() {
  var fade = GraphFade()
  fade.set(true, at: 0, reduced: false)
  #expect(fade.value(at: 0.075) == 0.5)
  fade.set(false, at: 0.075, reduced: false)
  #expect(fade.value(at: 0.075) == 0.5)
  #expect(fade.value(at: 0.15) == 0.25)
  #expect(fade.value(at: 0.23) == 0)
  fade.set(true, at: 1, reduced: true)
  #expect(fade.value(at: 1) == 1)
}

@Test func graphResizePreservesTheCurrentAndDestinationWorldPoints() {
  let small = CGRect(x: 0, y: 0, width: 402, height: 330)
  let large = CGRect(x: 0, y: 0, width: 874, height: 690)
  var motion = GraphMotion()
  motion.camera = GraphViewpoint(zoom: 2, center: GraphPoint(201, 165), origin: GraphPoint(12, 16))
  let target = GraphViewpoint(zoom: 3, center: GraphPoint(201, 165), origin: GraphPoint(23, 42))
  motion.fly(to: target, reduced: false)
  motion.resize(from: small, to: large)
  let center = GraphPoint(437, 345)
  #expect(motion.camera.world(center) == GraphPoint(12, 16))
  motion.advance(0, reduced: false)
  #expect(motion.camera.world(center) == GraphPoint(12, 16))
  motion.advance(.infinity, reduced: false)
  #expect(motion.camera.world(center) == GraphPoint(23, 42))
  motion.resize(from: large, to: small)
  #expect(motion.camera == target)
}

@Test func graphRefreshPreservesOnlyAnIdenticalView() async throws {
  let catalog = try documentationCatalog()
  func load(_ name: String, previous: BaseSnapshot? = nil, filter: String = "") async throws -> BaseSnapshot {
    let source = filter + "views:\n  - type: graph\n    name: \(name)\n"
    let request = catalog.graphView(source: source, selectedName: name)
    while request.state() == .loading { try await Task.sleep(for: .milliseconds(5)) }
    return try #require(BaseSnapshot(request, previous: previous))
  }
  let first = try await load("Notes")
  let graph = try #require(first.graph)
  #expect(!graph.model.nodes.isEmpty)
  let refreshed = try await load("Notes", previous: first)
  #expect(refreshed.graph === graph)
  let other = try await load("Links", previous: first)
  #expect(other.graph !== graph)
  let filtered = try await load("Notes", previous: first, filter: "filters: 'file.name == \"missing\"'\n")
  #expect(filtered.graph !== graph)
}
