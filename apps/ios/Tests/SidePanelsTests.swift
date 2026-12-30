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

// A view can redraw as soon as the change is announced, and nothing tells it again afterwards.
@MainActor @Test func theNewPanelIsReadableWhenItsChangeIsAnnounced() {
  let layout = PanelLayout(insets: EdgeInsets(), size: CGSize(width: 1210, height: 834), tablet: true)
  let navigation = ReaderNavigation()
  nonisolated(unsafe) var announced = navigation.panel(layout)
  #expect(announced == .files)

  withObservationTracking {
    _ = navigation.panel(layout)
  } onChange: {
    announced = MainActor.assumeIsolated { navigation.panel(layout) }
  }
  navigation.show(nil, layout)

  #expect(announced == nil)
}
