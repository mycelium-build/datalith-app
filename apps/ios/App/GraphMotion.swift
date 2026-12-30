import simd
import UIKit

struct GraphViewpoint: Equatable {
  var zoom: Float = 1
  var center = GraphPoint.zero
  var origin = GraphPoint.zero

  func screen(_ point: GraphPoint) -> GraphPoint { center + (point - origin) * zoom }
  func world(_ point: GraphPoint) -> GraphPoint { (point - center) / zoom + origin }

  func anchored(at finger: GraphPoint, world: GraphPoint, factor: Float) -> Self {
    let scale = min(8, max(min(0.02, zoom), zoom * factor))
    return Self(zoom: scale, center: finger, origin: world)
  }

  func opening(includingAll all: Self) -> Self {
    all.zoom >= zoom * 0.85 ? all : self
  }

  static func fit(_ points: [GraphPoint], indices: [Int], in area: CGRect) -> Self {
    var low = GraphPoint(repeating: .infinity), high = -low
    for i in indices {
      low = simd_min(low, points[i])
      high = simd_max(high, points[i])
    }
    let size = simd_max(high - low, GraphPoint(repeating: 1))
    let scale = min(1.5, Float(max(1, area.width - 32)) / size.x, Float(max(1, area.height - 32)) / size.y)
    let middle = GraphPoint(Float(area.midX), Float(area.midY))
    return Self(zoom: scale, center: indices.isEmpty ? middle : middle - (low + high) * (scale / 2))
  }
}

struct GraphMotion {
  var camera = GraphViewpoint()
  private var target: GraphViewpoint?
  private var flight: (from: GraphViewpoint, start: Double, duration: Double)?
  var velocity = GraphPoint.zero
  private var previous = CACurrentMediaTime()
  private(set) var fitting = true
  private(set) var includeAll = false
  var moving: Bool { target != nil || velocity != .zero }

  mutating func resize(from old: CGRect, to new: CGRect) {
    guard !old.isEmpty, old != new else { return }
    let delta = GraphPoint(Float(new.midX - old.midX), Float(new.midY - old.midY))
    camera.center += delta
    target?.center += delta
    flight?.from.center += delta
  }

  mutating func stop(keepFraming: Bool = false) {
    target = nil
    flight = nil
    velocity = .zero
    if !keepFraming { fitting = false }
  }

  mutating func frame(_ view: GraphViewpoint, immediate: Bool) {
    if immediate { camera = view; target = nil; flight = nil }
    else { target = view }
  }

  mutating func fly(to view: GraphViewpoint, fit: Bool = false, duration: Double = 0.48, reduced: Bool) {
    stop()
    fitting = fit
    includeAll = fit
    if reduced { camera = view; return }
    target = view
    flight = (camera, CACurrentMediaTime(), duration)
  }

  mutating func advance(_ time: Double, reduced: Bool) {
    let dt = min(1.0 / 15, max(0, time - previous))
    previous = time
    if reduced {
      camera = target ?? camera
      target = nil
      flight = nil
      velocity = .zero
    } else if let target {
      let from = flight?.from ?? camera
      let fraction: Float
      if let flight {
        let t = min(1, max(0, (time - flight.start) / flight.duration))
        fraction = Float(1 - pow(1 - t, 3))
      } else {
        fraction = Float(1 - exp(-dt / 0.09))
      }
      camera.zoom = from.zoom + (target.zoom - from.zoom) * fraction
      camera.origin = from.origin
      let end = target.screen(from.origin)
      camera.center = from.center + (end - from.center) * fraction
      if fraction == 1 || (abs(camera.zoom / target.zoom - 1) < 0.0001 && simd_distance(camera.center, end) < 0.05) {
        camera = target
        self.target = nil
        flight = nil
      }
    } else if velocity != .zero {
      let decay = Float(pow(0.93, dt * 60))
      camera.center += velocity * ((1 - decay) / 0.07)
      velocity = simd_length(velocity) * decay < 0.15 ? .zero : velocity * decay
    }
  }
}

extension CGPoint {
  var graphPoint: GraphPoint { GraphPoint(Float(x), Float(y)) }
  init(_ point: GraphPoint) { self.init(x: CGFloat(point.x), y: CGFloat(point.y)) }
}
