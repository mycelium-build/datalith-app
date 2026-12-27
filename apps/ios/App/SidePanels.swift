import SwiftUI

enum Panel {
  case files, outline
}

typealias Reveal = AnimatablePair<CGFloat, CGFloat>

struct PanelLayout {
  let insets: EdgeInsets
  let size: CGSize

  var split: Bool {
    // Between the short sides of a landscape phone and the unfolded Duo.
    let unfolded: CGFloat = 560
    return min(size.width, size.height) >= unfolded
  }

  var width: CGFloat {
    // Both panels take the same space from the text, excluding system controls.
    let column: CGFloat = 268
    let phoneDrawer: CGFloat = 340
    let noteStrip: CGFloat = 56
    return split ? column : min(phoneDrawer, max(0, size.width - noteStrip))
  }

  var fullWidth: CGFloat { size.width + insets.leading + insets.trailing }
  var fullHeight: CGFloat { size.height + insets.top + insets.bottom }

  func travel(_ side: Panel) -> CGFloat {
    width + (side == .files ? insets.leading : insets.trailing)
  }

  func side(startX: CGFloat, velocityX: CGFloat, visible: Reveal, hasOutline: Bool) -> Panel {
    guard hasOutline else { return .files }
    if visible == .zero { return velocityX > 0 ? .files : .outline }
    if !split { return visible.first > 0 ? .files : .outline }
    return startX < fullWidth / 2 ? .files : .outline
  }
}

private let settle = Spring(duration: 0.3, bounce: 0)

struct SidePanels<Files: View, Reader: View, Outline: View>: View {
  let layout: PanelLayout
  @Binding var panel: Panel?
  let hasOutline: Bool
  @ViewBuilder let files: Files
  @ViewBuilder let reader: Reader
  @ViewBuilder let outline: Outline

  @State private var swipe: Swipe?

  var body: some View {
    let rest = Reveal(panel == .files ? 1 : 0, panel == .outline ? 1 : 0)
    Motion(animatableData: swipe?.position ?? rest) { visible in
      let left = min(1, max(0, visible.first))
      let right = min(1, max(0, visible.second))
      let occupied = layout.split ? (left + right) * layout.width : 0
      let offset = left * layout.travel(.files) - (layout.split ? 0 : right * layout.travel(.outline))
      let modal = !layout.split && panel != nil
      ZStack(alignment: .leading) {
        sidebar(files, .files, left)
        if hasOutline {
          sidebar(outline, .outline, right)
            .frame(width: layout.fullWidth, alignment: .trailing)
        }
        reader
          .frame(width: layout.size.width - occupied)
          .frame(maxHeight: .infinity)
          .padding(.leading, layout.insets.leading * (layout.split ? 1 - left : 1))
          .padding(.trailing, layout.insets.trailing * (layout.split ? 1 - right : 1))
          .background(Colors.surface)
          .overlay(alignment: .leading) { divider(left) }
          .overlay(alignment: .trailing) { divider(right) }
          .accessibilityElement(children: .contain)
          .accessibilityActions {
            Button("Show Files") { panel = .files }
            if hasOutline { Button("Show Outline") { panel = .outline } }
            if panel != nil { Button("Close Panel") { panel = nil } }
          }
          .accessibilityHidden(modal)
          .allowsHitTesting(!modal)
          .overlay {
            if modal {
              Color.clear.contentShape(Rectangle()).onTapGesture { panel = nil }
                .accessibilityHidden(true)
            }
          }
          .offset(x: offset)
      }
      .frame(width: layout.fullWidth, height: layout.fullHeight, alignment: .leading)
      .contentShape(Rectangle())
      .gesture(HorizontalPan { pan in
        move(pan, from: Reveal(left, right))
      })
    }
    .transaction(value: panel) { transaction in
      if transaction.animation == nil { transaction.animation = .interpolatingSpring(settle) }
    }
    .accessibilityAction(.escape) { panel = nil }
  }

  private func divider(_ reveal: CGFloat) -> some View {
    Colors.border.frame(width: Tokens.borderWidth).opacity(reveal > 0 ? 1 : 0)
  }

  private func sidebar(_ content: some View, _ side: Panel, _ reveal: CGFloat) -> some View {
    let offset = (1 - reveal) * layout.travel(side) * (side == .files ? -1 : 1)
    return VStack(alignment: .leading, spacing: 0) {
      Text(side == .files ? "Files" : "Outline")
        .textStyle(.noteTitle)
        .foregroundStyle(Colors.text)
        .padding(.horizontal, Tokens.marginIos)
        .padding(.vertical, Tokens.fib13)
        .accessibilityAddTraits(.isHeader)
        .accessibilityAction(named: "Close Panel") { panel = nil }
      content
    }
    .padding(.top, layout.insets.top)
    .padding(.bottom, side == .files ? layout.insets.bottom : 0)
    .contentMargins(.bottom, side == .outline ? layout.insets.bottom : 0)
    .frame(width: layout.width, alignment: .leading)
    .padding(.leading, side == .files ? layout.insets.leading : 0)
    .padding(.trailing, side == .outline ? layout.insets.trailing : 0)
    .frame(maxHeight: .infinity, alignment: .top)
    .background(Colors.surfaceSidebar)
    .overlay {
      if !layout.split { Colors.scrim.opacity(1 - reveal).allowsHitTesting(false) }
    }
    .accessibilityElement(children: .contain)
    .accessibilityAddTraits(!layout.split && panel == side ? .isModal : [])
    .accessibilityHidden(panel != side)
    .offset(x: layout.split || reveal == 0 ? offset : 0)
    .allowsHitTesting(panel == side)
  }

  private func move(_ pan: UIPanGestureRecognizer, from visible: Reveal) {
    if pan.state == .began {
      let start = pan.location(in: pan.view).x - pan.translation(in: pan.view).x
      let side = layout.side(
        startX: start, velocityX: pan.velocity(in: nil).x, visible: visible, hasOutline: hasOutline)
      swipe = Swipe(origin: visible, side: side)
    }
    guard var drag = swipe else { return }
    let width = layout.travel(drag.side)
    guard width > 0 else {
      swipe = nil
      return
    }
    drag.progress = pan.translation(in: nil).x / width
    switch pan.state {
    case .began, .changed:
      swipe = drag
    case .ended:
      let speed = pan.velocity(in: nil).x / width
      let next = drag.destination(speed: speed)
      withAnimation(drag.spring(to: next, speed: speed)) {
        panel = next
        swipe = nil
      }
    default:
      withAnimation(.interpolatingSpring(settle)) { swipe = nil }
    }
  }
}

// The recognizer sees the two live edges, even when it interrupts a spring.
private struct Motion<Content: View>: View, Animatable {
  var animatableData: Reveal
  @ViewBuilder let content: (Reveal) -> Content

  var body: some View {
    content(animatableData)
  }
}

private struct Swipe {
  let origin: Reveal
  let side: Panel
  var progress: CGFloat = 0

  var position: Reveal {
    let left = min(1, max(0, origin.first + progress))
    let right = min(1, max(0, origin.second - progress))
    if origin.first > 0 && origin.second > 0 { return Reveal(left, right) }
    if side == .files { return Reveal(left, min(origin.second, right)) }
    return Reveal(min(origin.first, left), right)
  }

  func destination(speed: CGFloat) -> Panel? {
    let flickTime: CGFloat = 0.16
    var projected = self
    projected.progress += speed * flickTime
    let end = projected.position
    if end.first >= 0.5 { return .files }
    if end.second >= 0.5 { return .outline }
    return nil
  }

  func spring(to next: Panel?, speed: CGFloat) -> Animation {
    // SwiftUI measures initial velocity in remaining distances per second.
    let left = (next == .files ? 1 : 0) - position.first
    let right = position.second - (next == .outline ? 1 : 0)
    let distance = abs(left) >= abs(right) ? left : right
    return .interpolatingSpring(settle, initialVelocity: distance == 0 ? 0 : speed / distance)
  }
}

private struct HorizontalPan: UIGestureRecognizerRepresentable {
  let handle: (UIPanGestureRecognizer) -> Void

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
    handle(recognizer)
  }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      // A wide table or code sample owns horizontal drags inside its bounds.
      var item = touch.view
      while let current = item {
        if let scroll = current as? UIScrollView, scroll.contentSize.width > scroll.bounds.width + 1 {
          return false
        }
        item = current.superview
      }
      return true
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let pan = gestureRecognizer as? UIPanGestureRecognizer else { return false }
      let velocity = pan.velocity(in: nil)
      return abs(velocity.x) > abs(velocity.y)
    }

    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldBeRequiredToFailBy other: UIGestureRecognizer
    ) -> Bool {
      other == (other.view as? UIScrollView)?.panGestureRecognizer
    }
  }
}
