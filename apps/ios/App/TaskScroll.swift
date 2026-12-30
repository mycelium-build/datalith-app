import SwiftUI

func taskAfterFiltering(_ id: UInt64, order: [UInt64], remaining: Set<UInt64>) -> UInt64? {
  if remaining.contains(id) { return id }
  guard let index = order.firstIndex(of: id) else { return nil }
  return order[index...].first(where: remaining.contains) ?? order[..<index].last(where: remaining.contains)
}

@MainActor @Observable
final class TaskScroll {
  private var position = ScrollPosition(idType: UInt64.self)
  // A programmatic jump tracks the match, which can be halfway down the screen.
  @ObservationIgnored private var leading: (id: UInt64, clipped: Bool)?
  private var pending: (top: UInt64, order: [UInt64], restore: UInt64?)?
  private var replacement: (original: UInt64, shown: UInt64)?

  var binding: Binding<ScrollPosition> { Bindable(self).position }

  func beginFiltering() { leading = nil }

  func track(_ id: UInt64, in viewport: Namespace.ID, top: CGFloat) -> some View {
    Color.clear.onGeometryChange(for: Bool?.self) { proxy in
      let frame = proxy.frame(in: .named(viewport))
      guard frame.minY <= top && frame.maxY > top else { return nil }
      return frame.midY < top
    } action: { clipped in
      if let clipped { self.leading = (id, clipped) }
    }
  }

  func willFilter(_ rows: [TaskRow], writes: TaskWrites, reset: Bool) {
    defer { replacement = nil }
    pending = nil
    guard let leading else { return }
    let order = rows.map { writes.id(for: $0.line) }
    guard let index = order.firstIndex(of: leading.id) else { return }
    let top = order[leading.clipped && index + 1 < order.count ? index + 1 : index]
    let unmoved = replacement?.shown == top && !position.isPositionedByUser
    pending = (top, order, reset && unmoved ? replacement?.original : nil)
  }

  func didFilter(_ rows: [TaskRow], writes: TaskWrites) {
    guard let pending else { return }
    self.pending = nil
    guard !rows.isEmpty else { return }
    let remaining = Set(rows.map { writes.id(for: $0.line) })
    if let restore = pending.restore, remaining.contains(restore) {
      position.scrollTo(id: restore, anchor: .top)
    } else if let next = taskAfterFiltering(pending.top, order: pending.order, remaining: remaining) {
      if next != pending.top { replacement = (pending.top, next) }
      position.scrollTo(id: next, anchor: .top)
    }
  }

  func reveal(_ id: UInt64?, anchor: UnitPoint = .center) {
    pending = nil
    replacement = nil
    if let id { position.scrollTo(id: id, anchor: anchor) }
    else { position.scrollTo(edge: .top) }
  }
}

// Keep changes to the first visible row local to the scroll view.
struct TaskPosition: ViewModifier {
  let scroll: TaskScroll

  func body(content: Content) -> some View {
    content.scrollPosition(scroll.binding)
  }
}
