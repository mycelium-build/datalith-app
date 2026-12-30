import SwiftUI

enum Panel {
  case files, outline, both

  func shows(_ side: Panel) -> Bool { self == side || self == .both }

  func removing(_ side: Panel) -> Panel? {
    guard self == .both else { return self == side ? nil : self }
    return side == .files ? .outline : .files
  }
}

extension EnvironmentValues {
  @Entry var panelReveal = Reveal.zero
}

typealias Reveal = AnimatablePair<CGFloat, CGFloat>

struct PanelLayout: Equatable {
  let insets: EdgeInsets
  let size: CGSize
  var tablet = false
  var division: CGFloat?
  private(set) var tabRowHeight: CGFloat = 0

  var titlesAboveBar: Bool { tablet && split }
  var column: Bool { !tablet && insets.leading != insets.trailing }
  var duoBar: Bool { split && !tablet && !column }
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

  // While the iPad panels move, the note keeps the lines of its narrower end, so that no panel ever
  // covers a line. They wrap once: when a panel starts to open, or once it has closed.
  func steadyPanels(_ visible: Reveal) -> CGFloat {
    let point = 1 / width
    return ceil(visible.first + visible.second - point)
  }

  // The column glides between its centres at both ends of the movement.
  func column(besides panels: CGFloat, visible: CGFloat) -> (width: CGFloat, shift: CGFloat) {
    func margin(_ width: CGFloat) -> CGFloat { max(0, width - Tokens.measure - 2 * Tokens.marginIos) / 2 }
    let narrow = size.width - width * panels
    return (narrow, (margin(narrow + width) - margin(narrow)) * (visible - narrow) / width)
  }

  private static let inlineTabsWidth: CGFloat = 300 + 280

  func stackedTabs(_ panel: Panel?) -> Bool {
    tablet && documentWidth(panel) < Self.inlineTabsWidth
  }

  func tabRowProgress(documentWidth: CGFloat) -> (drop: CGFloat, expand: CGFloat) {
    let wide = size.width - (independent ? width : 0)
    guard wide - width < Self.inlineTabsWidth else { return (0, 0) }
    let travel: CGFloat = 80
    let start = min(wide, Self.inlineTabsWidth + travel)
    let progress = min(1, max(0, (start - documentWidth) / travel))
    return (min(1, progress * 2), max(0, progress * 2 - 1))
  }

  func placingTabs(documentWidth: CGFloat) -> PanelLayout {
    guard tablet else { return self }
    var reader = self
    let drop = split ? tabRowProgress(documentWidth: documentWidth).drop : (stackedTabs(nil) ? 1.0 : 0)
    reader.tabRowHeight = Tokens.rowIos * drop
    return reader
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

@MainActor private let tablet = UIDevice.current.userInterfaceIdiom == .pad
@MainActor private let settle = Spring(duration: 0.3, bounce: 0)

struct SidePanels<Files: View, Reader: View, Outline: View>: View {
  let layout: PanelLayout
  let windowInsets: EdgeInsets
  let open: OpenPanel
  let hasOutline: Bool
  var column = false
  let motion: PanelMotion
  @ViewBuilder let files: Files
  @ViewBuilder let reader: (PanelLayout) -> Reader
  @ViewBuilder let outline: Outline

  private var panel: Panel? {
    get { open.value }
    nonmutating set { open.value = newValue }
  }

  var body: some View {
    // Made once per movement, not once per frame.
    let filesSide = side(files, .files)
    let outlineSide = side(outline, .outline)
    motion.animate(panel) { visible in
      let left = min(1, max(0, visible.first))
      let right = min(1, max(0, visible.second))
      let occupied = layout.split ? left * layout.width(.files) + right * layout.width(.outline) : 0
      let offset = left * layout.travel(.files) - (layout.split ? 0 : right * layout.travel(.outline))
      let modal = !layout.split && panel != nil
      ZStack(alignment: .leading) {
        slide(filesSide, .files, left)
        if hasOutline {
          slide(outlineSide, .outline, right)
            .frame(width: layout.fullWidth, alignment: .trailing)
        }
        PanelReader(layout: layout.placingTabs(documentWidth: layout.size.width - occupied), content: reader)
          .environment(\.panelReveal, layout.duoBar ? Reveal(left, right) : .zero)
          .modifier(SteadyColumn(layout: layout, visible: layout.size.width - occupied,
            panels: column && layout.tablet && layout.split ? max(motion.swipe?.panels ?? 0, layout.steadyPanels(Reveal(left, right))) : nil))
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
    .accessibilityAction(.escape) { panel = nil }
  }

  private func divider(_ reveal: CGFloat) -> some View {
    Colors.border.frame(width: Tokens.borderWidth).opacity(reveal > 0 ? 1 : 0)
  }

  private func titleInset(_ side: Panel, top: CGFloat) -> CGFloat {
    if layout.titlesAboveBar { return max(0, top - Tokens.fib8) }
    if layout.duoBar && side == .files { return max(0, top - 58) }
    // The vertical toolbar removes the top safe area on the inner display.
    if layout.split && layout.column { return max(24, top) }
    return top
  }

  private func side(_ content: some View, _ side: Panel) -> some View {
    let margins = layout.split ? windowInsets : layout.insets
    return content.safeAreaBar(edge: .top, alignment: .leading, spacing: 0) {
      PanelTitle(side: side, besideToggle: layout.split && side == .files && !layout.column, duo: layout.duoBar)
        .foregroundStyle(layout.titlesAboveBar ? Color.clear : Colors.text)
        .accessibilityAddTraits(.isHeader)
        .accessibilityAction(named: "Close Panel") { panel = panel?.removing(side) }
        .padding(.top, titleInset(side, top: margins.top))
    }
    .modifier(PanelTitleEdge())
    .contentMargins(.bottom, side == .outline ? margins.bottom : 0)
    .frame(width: layout.width(side), alignment: .leading)
    .padding(.leading, side == .files ? layout.insets.leading : 0)
    .padding(.trailing, side == .outline ? layout.insets.trailing : 0)
    .frame(maxHeight: .infinity, alignment: .top)
    .background(Colors.surfaceSidebar)
  }

  private func slide(_ content: some View, _ side: Panel, _ reveal: CGFloat) -> some View {
    let offset = (1 - reveal) * layout.travel(side) * (side == .files ? -1 : 1)
    return content.overlay {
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
      motion.swipe = Swipe(origin: visible, side: side, independent: layout.independent)
    }
    guard var drag = motion.swipe else { return }
    let width = layout.travel(drag.side)
    guard width > 0 else {
      motion.swipe = nil
      return
    }
    drag.progress = pan.translation(in: nil).x / width
    drag.panels = max(drag.panels, layout.steadyPanels(drag.position))
    switch pan.state {
    case .began, .changed:
      motion.swipe = drag
    case .ended:
      let speed = pan.velocity(in: nil).x / width
      let next = drag.destination(speed: speed)
      withAnimation(drag.spring(to: next, speed: speed)) {
        panel = next
        motion.swipe = nil
      }
    default:
      withAnimation(.interpolatingSpring(settle)) { motion.swipe = nil }
    }
  }
}

private struct SteadyColumn: ViewModifier {
  let layout: PanelLayout
  let visible: CGFloat
  let panels: CGFloat?

  func body(content: Content) -> some View {
    if layout.tablet {
      let column = panels.map { layout.column(besides: $0, visible: visible) } ?? (visible, 0)
      content.frame(width: column.width)
        .offset(x: column.shift)
        .frame(width: visible, alignment: .leading)
        .clipped()
    } else {
      content.frame(width: visible)
    }
  }
}

// Resizing the frame needn't rebuild the document while the tab row stays put.
private struct PanelReader<Content: View>: View {
  let layout: PanelLayout
  let content: (PanelLayout) -> Content

  var body: some View { content(layout) }
}

private struct PanelTitleEdge: ViewModifier {
  @State private var scrolled = false

  func body(content: Content) -> some View {
    content
      .scrollEdgeEffectStyle(.hard, for: .top)
      .scrollEdgeEffectHidden(!scrolled, for: .top)
      .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y > -$0.contentInsets.top } action: { _, value in
        scrolled = value
      }
  }
}

private struct PanelTitle: View {
  let side: Panel
  let besideToggle: Bool
  var duo = false

  var body: some View {
    let inBar = duo && besideToggle
    Text(side == .files ? "Files" : "Outline")
      .textStyle(.noteTitle)
      .padding(.leading, besideToggle ? (duo ? 82 : 70) : Tokens.marginIos)
      .padding(.trailing, Tokens.marginIos)
      .frame(minHeight: inBar ? Tokens.barIos : nil)
      .padding(.top, inBar ? 0 : Tokens.fib13)
      .padding(.bottom, Tokens.fib13)
  }
}

@Observable
final class PanelMotion {
  fileprivate var swipe: Swipe?

  @MainActor func tabletBar<Content: View>(_ layout: PanelLayout, _ panel: Panel?,
    @ViewBuilder content: @escaping (CGFloat, CGFloat) -> Content
  ) -> some View {
    animate(panel) { reveal in
      content(layout.width * min(1, max(0, reveal.first)), layout.width * min(1, max(0, reveal.second)))
    }
  }

  @MainActor fileprivate func animate<Content: View>(_ panel: Panel?, @ViewBuilder content: @escaping (Reveal) -> Content) -> some View {
    let rest = Reveal(panel?.shows(.files) == true ? 1 : 0, panel?.shows(.outline) == true ? 1 : 0)
    return Motion(animatableData: swipe?.position ?? rest, content: content)
      .transaction(value: panel) { transaction in
        if transaction.animation == nil { transaction.animation = .interpolatingSpring(settle) }
      }
  }
}

// The iPad navigation bar blurs content below it while its buttons move.
struct PanelTitles: View {
  let layout: PanelLayout
  let open: OpenPanel
  let motion: PanelMotion

  var body: some View {
    motion.animate(open.value) { reveal in
      HStack(spacing: 0) {
        title(.files, reveal.first)
        Spacer(minLength: 0)
        title(.outline, reveal.second)
      }
    }
    .foregroundStyle(Colors.text)
    .padding(.top, max(0, layout.insets.top - Tokens.fib8))
    .frame(maxHeight: .infinity, alignment: .top)
    .ignoresSafeArea(.container)
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityHidden(true)
  }

  private func title(_ side: Panel, _ reveal: CGFloat) -> some View {
    let edge: Alignment = side == .files ? .leading : .trailing
    let width = layout.width(side)
    return PanelTitle(side: side, besideToggle: side == .files)
      .frame(width: width, alignment: .leading)
      .mask(alignment: edge) {
        Rectangle().frame(width: width * min(1, max(0, reveal)))
      }
  }
}

private struct Swipe {
  let origin: Reveal
  let side: Panel
  let independent: Bool
  var progress: CGFloat = 0
  // The finger can come back: the note keeps its lines until the panel rests.
  var panels: CGFloat = 0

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

  @MainActor func spring(to next: Panel?, speed: CGFloat) -> Animation {
    // SwiftUI measures initial velocity in remaining distances per second.
    let left = (next?.shows(.files) == true ? 1 : 0) - position.first
    let right = position.second - (next?.shows(.outline) == true ? 1 : 0)
    let distance = abs(left) >= abs(right) ? left : right
    let pace = distance == 0 ? 0 : speed / distance
    // On iPad, a spring slower than the finger would run past the edge and stop dead there.
    let fast = tablet && pace > 2 * .pi / settle.duration
    return .interpolatingSpring(fast ? Spring(duration: 2 * .pi / pace, bounce: 0) : settle, initialVelocity: pace)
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
