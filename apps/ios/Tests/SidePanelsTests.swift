import SwiftUI
import Testing

@testable import DatalithDuo

@Test func directionChoosesThePanelUntilOneIsVisible() {
  let layout = PanelLayout(insets: EdgeInsets(), size: CGSize(width: 951, height: 669))
  let left = layout.fullWidth / 4
  let right = layout.fullWidth - left

  #expect(layout.side(startX: right, velocityX: 1, visible: .zero, hasOutline: true) == .files)
  #expect(layout.side(startX: left, velocityX: -1, visible: .zero, hasOutline: true) == .outline)
  #expect(layout.side(startX: right, velocityX: 1, visible: Reveal(0, 1), hasOutline: true) == .outline)
  #expect(layout.side(startX: left, velocityX: -1, visible: Reveal(1, 0), hasOutline: true) == .files)
  #expect(layout.side(startX: right, velocityX: -1, visible: .zero, hasOutline: false) == .files)
}
