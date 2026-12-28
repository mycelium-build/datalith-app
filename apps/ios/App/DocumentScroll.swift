import SwiftUI

struct DocumentScroll: ViewModifier {
  let phone: Bool
  let searchTop: CGFloat?
  let hideBars: (Bool) -> Void
  var onDrag: (() -> Void)? = nil
  let find: () -> Void

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var tracking = false
  @State private var beganAtTop = false
  @State private var canScroll = false
  @State private var movement: CGFloat = 0
  @State private var lastY: CGFloat = 0
  @State private var pull: CGFloat = 0

  func body(content: Content) -> some View {
    content
      .scrollDismissesKeyboard(.interactively)
      .onScrollPhaseChange { _, phase, context in
        let scroll = context.geometry
        if !tracking && (phase == .tracking || phase == .interacting) {
          beganAtTop = scroll.contentOffset.y + scroll.contentInsets.top <= 1
          canScroll = scroll.contentSize.height > scroll.containerSize.height
          movement = 0
          lastY = 0
        }
        if phase == .interacting { onDrag?() }
        tracking = phase == .tracking || phase == .interacting
        if !tracking && pull > 0 { release() }
      }
      .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top < 8 } action: { _, nearTop in
        if phone && nearTop { hideBars(false) }
      }
      .gesture(VerticalDrag { y in
        if tracking { update(y) }
      })
      .overlay(alignment: .top) {
        if let searchTop, pull > 0 {
          FindInView(query: .constant(""), preview: true) {}
            .frame(maxWidth: Tokens.measure)
            .padding(.horizontal, Tokens.fib13)
            .frame(height: Tokens.rowIos * (1 - exp(-pull / 90)), alignment: .bottom)
            .clipped()
            .padding(.top, searchTop)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
      }
  }

  private func update(_ y: CGFloat) {
    if beganAtTop && searchTop != nil { pull = max(0, y) }
    guard phone, canScroll else { return }
    // Measure the finger in window coordinates. Moving the bars changes the scroll insets.
    let delta = lastY - y
    lastY = y
    movement = delta * movement < 0 ? delta : movement + delta
    if movement < -12 { hideBars(false) }
    if movement > 24 && (!beganAtTop || y < -8) { hideBars(true) }
  }

  private func release() {
    let open = pull > 110
    withAnimation(open || reduceMotion ? nil : .easeOut(duration: 0.22)) {
      pull = 0
      if open { find() }
    }
  }
}

// Observe vertical travel without claiming the horizontal swipe used by the panels.
private struct VerticalDrag: UIGestureRecognizerRepresentable {
  let update: (CGFloat) -> Void

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
    if pan.state == .began || pan.state == .changed { update(pan.translation(in: nil).y) }
  }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
      guard let pan = gesture as? UIPanGestureRecognizer else { return false }
      let v = pan.velocity(in: nil)
      return abs(v.y) > abs(v.x)
    }

    func gestureRecognizer(_ gesture: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
      true
    }
  }
}
