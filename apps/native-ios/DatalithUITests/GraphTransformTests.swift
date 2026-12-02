import XCTest

final class GraphTransformTests: XCTestCase {
  func testLabelCullingUsesSelectionThenNeighboursThenSizeWithStableTies() {
    func label(_ node: Int, x: CGFloat, _ priority: GraphLabel.Priority, _ radius: CGFloat) -> GraphLabel {
      GraphLabel(node: node, frame: CGRect(x: x, y: 0, width: 40, height: 20),
                 priority: priority, radius: radius)
    }
    let candidates = [
      label(1, x: 10, .neighbour, 8), label(2, x: 0, .selected, 1),
      label(3, x: 45, .other, 20), label(4, x: 50, .neighbour, 2),
      label(5, x: 110, .other, 1), label(6, x: 120, .other, 6), label(7, x: 115, .other, 6),
    ]
    XCTAssertEqual(GraphLabel.visible(candidates).map(\.node), [2, 4, 6])
    XCTAssertEqual(GraphLabel.visible(candidates.reversed()).map(\.node), [2, 4, 6])
    XCTAssertTrue(GraphLabel.visible([]).isEmpty)
  }

  func testScreenAndWorldRoundTripAtNonzeroPan() {
    let size = CGSize(width: 350, height: 600)
    let camera = GraphTransform(pan: CGPoint(x: -20, y: 35), zoom: 2)
    let world = CGPoint(x: 10, y: -7)
    XCTAssertEqual(camera.screen(world, in: size), CGPoint(x: 175, y: 321))
    XCTAssertEqual(camera.world(CGPoint(x: 175, y: 321), in: size), world)
  }

  func testMovingPinchMidpointStaysAnchoredAcrossZoomLimits() {
    let size = CGSize(width: 480, height: 720)
    let original = GraphTransform(pan: CGPoint(x: 16, y: -34), zoom: 0.8)
    let world = original.world(CGPoint(x: 180, y: 290), in: size)
    let end = CGPoint(x: 120, y: 360)
    for (requested, expected): (CGFloat, CGFloat) in [(0.01, 0.1), (2.5, 2.5), (10, 8)] {
      let camera = GraphTransform.anchored(world, at: end, zoom: requested, in: size)
      XCTAssertEqual(camera.zoom, expected)
      XCTAssertEqual(camera.screen(world, in: size), end)
    }
  }

  func testFingerTargetsPreferNearestCentreAndRespectCircleBoundary() {
    let frames = [
      GraphTransform.hitFrame(center: CGPoint(x: 0, y: 0), radius: 2),
      GraphTransform.hitFrame(center: CGPoint(x: 25, y: 0), radius: 30),
    ]
    XCTAssertEqual(frames[0].width, 44)
    XCTAssertEqual(frames[1].width, 60)
    func hit(_ x: CGFloat, _ y: CGFloat) -> Int? {
      GraphTransform.nearest(to: CGPoint(x: x, y: y), count: frames.count) { frames[$0] }
    }
    XCTAssertEqual(hit(8, 0), 0)
    XCTAssertEqual(hit(16, 0), 1)
    XCTAssertEqual(hit(55, 0), 1)
    XCTAssertNil(hit(-21, -21))
  }
}
