import SwiftUI

enum Panel {
  case files, outline, both

  func shows(_ side: Panel) -> Bool { self == side || self == .both }

  func removing(_ side: Panel) -> Panel? {
    guard self == .both else { return self == side ? nil : self }
    return side == .files ? .outline : .files
  }
}

typealias Reveal = AnimatablePair<CGFloat, CGFloat>

struct PanelLayout {
  let insets: EdgeInsets
  let size: CGSize
  var tablet = false
  var division: CGFloat?

  var column: Bool { !tablet && insets.leading != insets.trailing }
  var phone: Bool { !tablet && !split && !column }
  // On the phone the inner navigation stack already follows the keyboard.
  var inputBottom: CGFloat { phone ? 0 : insets.bottom }

  // The phone reader fills the window. Reserve the resting bars even while they slide away.
  var reading: PanelLayout {
    guard phone else { return self }
    let bar: CGFloat = 54
    var margins = insets
    margins.top += bar
    margins.bottom += bar
    return PanelLayout(insets: margins, size: CGSize(width: size.width, height: size.height - 2 * bar))
  }

  var independent: Bool { tablet && fullWidth > fullHeight && size.width >= 850 }

  func toggle(_ side: Panel, in panel: Panel?) -> Panel? {
    if panel?.shows(side) == true { return panel?.removing(side) }
    return independent && panel != nil ? .both : side
  }

  func documentWidth(_ panel: Panel?) -> CGFloat {
    guard split else { return size.width }
    return size.width - (panel?.shows(.files) == true ? width(.files) : 0)
      - (panel?.shows(.outline) == true ? width(.outline) : 0)
  }

  func stackedTabs(_ panel: Panel?) -> Bool {
    tablet && documentWidth(panel) - 300 < 280
  }

  var split: Bool {
    // Between the short sides of a landscape phone and the unfolded Duo.
    let unfolded: CGFloat = 560
    return tablet ? size.width >= 640 : min(fullWidth, fullHeight) >= unfolded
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

  func width(_ side: Panel) -> CGFloat {
    guard let division else { return width }
    return side == .files ? division : size.width - division
  }

  func travel(_ side: Panel) -> CGFloat {
    width(side) + (side == .files ? insets.leading : insets.trailing)
  }

  func side(startX: CGFloat, velocityX: CGFloat, visible: Reveal, hasOutline: Bool) -> Panel {
    guard hasOutline else { return .files }
    if independent { return startX < fullWidth / 2 ? .files : .outline }
    if visible == .zero { return velocityX > 0 ? .files : .outline }
    if !split { return visible.first > 0 ? .files : .outline }
    return startX < fullWidth / 2 ? .files : .outline
  }
}

extension PanelLayout {
  @MainActor init(proxy: GeometryProxy) {
    self.init(insets: proxy.safeAreaInsets, size: proxy.size)
    tablet = UIDevice.current.userInterfaceIdiom == .pad
    if #available(iOS 27.1, *), split, !tablet, fullWidth > fullHeight,
      let fold = proxy.reservedRegions(kind: .division).first, fold.frame.height > fold.frame.width
    {
      division = fold.frame.midX
    }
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
    let rest = Reveal(panel?.shows(.files) == true ? 1 : 0, panel?.shows(.outline) == true ? 1 : 0)
    Motion(animatableData: swipe?.position ?? rest) { visible in
      let left = min(1, max(0, visible.first))
      let right = min(1, max(0, visible.second))
      let occupied = layout.split ? left * layout.width(.files) + right * layout.width(.outline) : 0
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

  private func besideToggle(_ side: Panel) -> Bool {
    layout.split && side == .files && !layout.column
  }

  private func title(_ side: Panel) -> some View {
    Text(side == .files ? "Files" : "Outline")
      .textStyle(.noteTitle)
      .foregroundStyle(Colors.text)
      .padding(.leading, besideToggle(side) ? 70 : Tokens.marginIos)
      .padding(.trailing, Tokens.marginIos)
      .padding(.vertical, Tokens.fib13)
      .accessibilityAddTraits(.isHeader)
      .accessibilityAction(named: "Close Panel") { panel = panel?.removing(side) }
  }

  private func titleOpacity(_ side: Panel, offset: CGFloat) -> Double {
    guard layout.tablet && layout.split else { return 1 }
    guard panel?.shows(side) == true else { return 0 }
    // The toolbar stays at its resting position until the finger lets go.
    return max(0, 1 - abs(offset) / Tokens.fib8)
  }

  private func sidebar(_ content: some View, _ side: Panel, _ reveal: CGFloat) -> some View {
    let offset = (1 - reveal) * layout.travel(side) * (side == .files ? -1 : 1)
    return VStack(alignment: .leading, spacing: 0) {
      title(side)
        .opacity(titleOpacity(side, offset: offset))
      content
    }
    .padding(.top, besideToggle(side) || (layout.tablet && layout.split) ? max(0, layout.insets.top - 58) : layout.insets.top)
    .padding(.bottom, side == .files ? layout.insets.bottom : 0)
    .contentMargins(.bottom, side == .outline ? layout.insets.bottom : 0)
    .frame(width: layout.width(side), alignment: .leading)
    .padding(.leading, side == .files ? layout.insets.leading : 0)
    .padding(.trailing, side == .outline ? layout.insets.trailing : 0)
    .frame(maxHeight: .infinity, alignment: .top)
    .background(Colors.surfaceSidebar)
    .overlay {
      if !layout.split { Colors.scrim.opacity(1 - reveal).allowsHitTesting(false) }
    }
    .accessibilityElement(children: .contain)
    .accessibilityAddTraits(!layout.split && panel == side ? .isModal : [])
    .accessibilityHidden(panel?.shows(side) != true)
    .offset(x: layout.split || reveal == 0 ? offset : 0)
    .allowsHitTesting(panel?.shows(side) == true)
  }

  private func move(_ pan: UIPanGestureRecognizer, from visible: Reveal) {
    if pan.state == .began {
      let start = pan.location(in: pan.view).x - pan.translation(in: pan.view).x
      let side = layout.side(
        startX: start, velocityX: pan.velocity(in: nil).x, visible: visible, hasOutline: hasOutline)
      swipe = Swipe(origin: visible, side: side, independent: layout.independent)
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
  let independent: Bool
  var progress: CGFloat = 0

  var position: Reveal {
    let left = min(1, max(0, origin.first + progress))
    let right = min(1, max(0, origin.second - progress))
    if independent {
      return side == .files ? Reveal(left, origin.second) : Reveal(origin.first, right)
    }
    if origin.first > 0 && origin.second > 0 { return Reveal(left, right) }
    if side == .files { return Reveal(left, min(origin.second, right)) }
    return Reveal(min(origin.first, left), right)
  }

  func destination(speed: CGFloat) -> Panel? {
    let flickTime: CGFloat = 0.16
    var projected = self
    projected.progress += speed * flickTime
    let end = projected.position
    if independent && end.first >= 0.5 && end.second >= 0.5 { return .both }
    if end.first >= 0.5 { return .files }
    if end.second >= 0.5 { return .outline }
    return nil
  }

  func spring(to next: Panel?, speed: CGFloat) -> Animation {
    // SwiftUI measures initial velocity in remaining distances per second.
    let left = (next?.shows(.files) == true ? 1 : 0) - position.first
    let right = position.second - (next?.shows(.outline) == true ? 1 : 0)
    let distance = abs(left) >= abs(right) ? left : right
    return .interpolatingSpring(settle, initialVelocity: distance == 0 ? 0 : speed / distance)
  }
}

struct HorizontalPan: UIGestureRecognizerRepresentable {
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
    private let graphEdge: CGFloat = 44
    private weak var horizontal: UIScrollView?

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      horizontal = nil
      var item = touch.view
      while let current = item {
        if let image = current as? ImageScrollView { return image.zoomScale <= image.minimumZoomScale }
        if current is GraphSurface { return touch.location(in: current).x <= graphEdge }
        if let scroll = current as? UIScrollView, scroll.contentSize.width > scroll.bounds.width + 1 {
          horizontal = scroll
          break
        }
        item = current.superview
      }
      return true
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let pan = gestureRecognizer as? UIPanGestureRecognizer else { return false }
      let velocity = pan.velocity(in: nil)
      guard abs(velocity.x) > abs(velocity.y) else { return false }
      guard let scroll = horizontal else { return true }
      let start = -scroll.adjustedContentInset.left
      return velocity.x > 0 && scroll.contentOffset.x <= start + 1
    }

    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldBeRequiredToFailBy other: UIGestureRecognizer
    ) -> Bool {
      if other.view is GraphSurface, other is UIPanGestureRecognizer { return true }
      return other == (other.view as? UIScrollView)?.panGestureRecognizer
    }
  }
}
