import Accelerate
import QuartzCore
import os

typealias GraphPoint = SIMD2<Float>

struct GraphStep {
  let previous: [GraphPoint]
  let current: [GraphPoint]
  let time: Double
  let number: Int
  let settled: Bool

  func sample(at now: Double, into result: inout [GraphPoint]) {
    var t = Float(min(1, max(0, (now - time) * 60)))
    guard !settled, t < 1, previous.count == current.count, !current.isEmpty else {
      result = current
      return
    }
    if result.count != current.count { result = current }
    previous.withUnsafeBytes { a in
      current.withUnsafeBytes { b in
        result.withUnsafeMutableBytes { out in
          vDSP_vintb(a.bindMemory(to: Float.self).baseAddress!, 1,
            b.bindMemory(to: Float.self).baseAddress!, 1, &t,
            out.bindMemory(to: Float.self).baseAddress!, 1, vDSP_Length(current.count * 2))
        }
      }
    }
  }
}

final class GraphEngine: Sendable {
  let model: GraphModel
  let degree: [Int]
  let priority: [Int]
  private let graph: MobileGraph
  private let worker = DispatchQueue(label: "build.mycelium.graph", qos: .userInitiated)
  private struct State {
    var step: GraphStep?
    var move: (UInt32, GraphPoint)?
    var pinned: UInt32?
    var running = false
    var visible = false
    var reduced = false
    var warmUntil = 0.0
  }
  private let state = OSAllocatedUnfairLock(initialState: State())

  init(_ graph: MobileGraph, model: GraphModel) {
    self.graph = graph
    GraphMetal.prepare()
    self.model = model
    var counts = Array(repeating: 0, count: model.nodes.count)
    for edge in model.edges {
      counts[Int(edge.source)] += 1
      counts[Int(edge.target)] += 1
    }
    degree = counts
    // Interleave equal-degree rows on large maps, as on Android.
    var indices = Array(counts.indices)
    if counts.count >= 1000 {
      var order = [0]
      while order.count < counts.count { order = order.map { $0 * 2 } + order.map { $0 * 2 + 1 } }
      indices = order.filter { $0 < counts.count }
    }
    priority = indices.sorted { counts[$0] > counts[$1] }
  }

  var latest: GraphStep? {
    state.withLock { state in
      guard let step = state.step, step.number >= 30 || step.settled || step.time >= state.warmUntil else { return nil }
      if step.settled && state.running && state.pinned == nil { return nil }
      return step
    }
  }

  func show(reduced: Bool) {
    start {
      if !$0.visible { $0.warmUntil = CACurrentMediaTime() + 0.088 }
      $0.visible = true
      $0.reduced = reduced
    }
  }

  func hide() {
    state.withLock { $0.visible = false; $0.pinned = nil }
  }

  func move(_ index: UInt32, to point: GraphPoint) {
    start {
      $0.move = (index, point)
      $0.pinned = index
    }
  }

  func release() { state.withLock { $0.pinned = nil } }

  private func start(_ update: (inout State) -> Void) {
    let wake = state.withLock { state in
      update(&state)
      guard !state.running, state.step?.settled != true || state.move != nil else { return false }
      state.running = true
      return true
    }
    if wake { worker.async { [weak self] in self?.advance() } }
  }

  // Only this queue enters Rust. Never hold the mailbox lock during an FFI call.
  private func advance(due: Double = CACurrentMediaTime(), interrupted: Bool = false) {
    guard state.withLock({ s in
      if !s.visible { s.running = false }
      return s.visible
    }) else { return }
    let input = state.withLock { s in
      defer { s.move = nil }
      return (s.step, s.move, s.pinned)
    }
    let (last, move, pinned) = input
    if let (index, point) = move {
      _ = graph.moveNode(node: index, x: point.x, y: point.y)
    }
    var before = last?.current ?? []
    if let (index, point) = move, !before.isEmpty { before[Int(index)] = point }
    guard let frame = completeStep(before, pinned: pinned, reset: last == nil || interrupted) else {
      worker.async { [weak self] in self?.advance(interrupted: true) }
      return
    }
    let points = [GraphPoint](unsafeUninitializedCapacity: model.nodes.count) { buffer, count in
      count = frame.positions.copyBytes(to: UnsafeMutableRawBufferPointer(buffer)) / MemoryLayout<GraphPoint>.stride
    }
    let step = GraphStep(previous: before, current: points, time: CACurrentMediaTime(),
      number: (last?.number ?? 0) + 1, settled: frame.settled)
    publish(step, due: due)
  }

  private func publish(_ step: GraphStep, due: Double) {
    let next: Double? = state.withLock { s in
      s.step = step
      let warm = step.number < 30 && step.time < s.warmUntil
      guard s.visible && (!step.settled || s.move != nil) else {
        s.running = false
        return nil
      }
      if warm || (s.reduced && s.pinned == nil) { return step.time }
      // A late wake-up shortens only the next wait. Never queue catch-up steps.
      return max(step.time, due + 1.0 / 60)
    }
    if let next {
      worker.asyncAfter(deadline: .now() + max(0, next - CACurrentMediaTime())) { [weak self] in
        self?.advance(due: next)
      }
    }
  }

  private func completeStep(_ before: [GraphPoint], pinned: UInt32?, reset: Bool) -> GraphFrame? {
    let seed = reset ? graph.advance(budgetMicros: 0, pinned: pinned).positions : nil
    repeat {
      let frame = graph.advance(budgetMicros: 1000, pinned: pinned)
      if frame.settled || model.nodes.count <= 1 { return frame }
      let unchanged = seed.map { $0 == frame.positions } ?? before.withUnsafeBytes { bytes in
        frame.positions.withUnsafeBytes { memcmp(bytes.baseAddress!, $0.baseAddress!, bytes.count) == 0 }
      }
      if !unchanged { return frame }
    } while state.withLock({ $0.visible && $0.pinned == pinned })
    return nil
  }
}
