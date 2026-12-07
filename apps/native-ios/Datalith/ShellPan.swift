import SwiftUI
import UIKit.UIGestureRecognizerSubclass

/// What a pan of the shell drives: the drawer, the docked sidebar of a `columns` layout (`dock`:
/// shown or collapsed, as by the content bar's toggle), the pull that opens search, or the push that
/// leaves it.
enum ShellAxis { case drawer, dock, search, dismissSearch }

/// A marker in the shell's coordinate space. Installing on its window lets the scroll view
/// and text interactions see the same touches without placing a hit target over either.
struct ShellPan: UIViewRepresentable {
  let blocked: Bool
  let wide: Bool
  let drawer: Bool
  /// A wide layout whose docked sidebar the person may hide (`PaneLayout.hideable`): a horizontal
  /// swipe shows it when collapsed, and a swipe back over it collapses it.
  var collapsible = false
  /// The docked sidebar is shown.
  var docked = false
  let sidebarFrame: CGRect
  var foldChanged: (FoldState) -> Void
  let drawerWidth: CGFloat
  let editing: Bool
  let searching: Bool
  var rowTouchMoved: (Bool) -> Void
  var moved: (ShellAxis, CGFloat) -> Void
  var ended: (ShellAxis, CGFloat, CGFloat, Bool) -> Void

  final class Marker: UIView {
    let pan = AxisPan()
    override func didMoveToWindow() {
      super.didMoveToWindow()
      pan.view?.removeGestureRecognizer(pan)
      if let window { window.addGestureRecognizer(pan) }
    }
  }

  func makeUIView(context: Context) -> Marker {
    let marker = Marker()
    if #available(iOS 27.1, *) {
      marker.addInteraction(UIHingeInteraction { [weak marker] _, update in
        let state: FoldState
        switch update.hinge?.status {
        case .closed: state = .closed
        case .partiallyOpen: state = .partial
        case .fullyOpen: state = .flat
        default: state = .unavailable
        }
        DispatchQueue.main.async { marker?.pan.config?.foldChanged(state) }
      })
    }
    marker.isUserInteractionEnabled = false
    marker.pan.marker = marker
    marker.pan.delegate = marker.pan
    marker.pan.cancelsTouchesInView = true
    marker.pan.delaysTouchesBegan = true
    marker.pan.config = self
    return marker
  }
  func updateUIView(_ marker: Marker, context: Context) { marker.pan.config = self }
  static func dismantleUIView(_ marker: Marker, coordinator: ()) {
    marker.pan.view?.removeGestureRecognizer(marker.pan)
  }
}

final class AxisPan: UIGestureRecognizer, UIGestureRecognizerDelegate {
  weak var marker: UIView?
  var config: ShellPan?
  private var axis: ShellAxis?
  private var origin = CGPoint.zero
  private var beganAt: TimeInterval = 0
  private var lastTime: TimeInterval = 0
  private var last = CGPoint.zero
  private var velocity: CGFloat = 0
  private var scrolls = [UIScrollView]()
  private var horizontalScroller: UIScrollView?
  private var axisLockedHorizontal = false
  private var atTop = true
  private var startedInSidebar = false

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    if event.allTouches?.count != 1 {
      if let axis { config?.ended(axis, 0, 0, true) }
      state = axis == nil ? .failed : .cancelled
      return
    }
    guard let touch = touches.first, let marker, let config,
      !config.blocked, touch.view?.window === marker.window
    else {
      state = .failed
      return
    }
    if let graph = touch.view as? GraphTouchSurface,
      graph.node(at: touch.location(in: graph)) != nil {
      state = .failed
      return
    }
    config.rowTouchMoved(false)
    origin = touch.location(in: marker)
    guard marker.bounds.contains(origin) else {
      state = .failed
      return
    }
    startedInSidebar =
      config.wide ? config.sidebarFrame.contains(origin) : config.drawer && origin.x < config.drawerWidth
    last = origin
    beganAt = touch.timestamp
    lastTime = beganAt
    var item = touch.view
    while let current = item {
      if let scroll = current as? UIScrollView { scrolls.append(scroll) }
      item = current.superview
    }
    if scrolls.contains(where: { $0 is ImageScrollView && $0.zoomScale > 1 }) {
      state = .failed
      return
    }
    horizontalScroller = scrolls.first { $0.contentSize.width > $0.bounds.width + 1 }
    atTop = scrolls.allSatisfy { $0.contentOffset.y <= -$0.adjustedContentInset.top + 1 }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let touch = touches.first, let config else { return }
    let point = touch.location(in: marker)
    let dx = point.x - origin.x
    let dy = point.y - origin.y
    if axis == nil {
      guard max(abs(dx), abs(dy)) >= 10 else { return }
      config.rowTouchMoved(true)
      guard axisLockedHorizontal || touch.timestamp - beganAt < 0.45 else {
        state = .failed
        return
      }
      if axisLockedHorizontal || abs(dx) > abs(dy) {
        // The drawer opens rightward and closes leftward; so does a collapsible docked sidebar,
        // closed by a swipe that starts over it.
        let open = config.wide ? config.docked : config.drawer
        let allowed =
          config.wide
          ? config.collapsible && (open ? dx < 0 && startedInSidebar : dx > 0)
          : open ? dx < 0 : dx > 0
        guard allowed else {
          state = .failed
          return
        }
        axisLockedHorizontal = true
        if !open, let scroll = horizontalScroller,
          scroll.contentOffset.x > -scroll.adjustedContentInset.left + 1
        {
          origin.x = point.x
          last = point
          lastTime = touch.timestamp
          return
        }
        axis = config.wide ? .dock : .drawer
      } else {
        guard !startedInSidebar, !(config.drawer && !config.wide), !config.editing, atTop else {
          state = .failed
          return
        }
        if config.searching && dy < 0 {
          axis = .dismissSearch
        } else if !config.searching && dy > 0 {
          axis = .search
        } else {
          state = .failed
          return
        }
      }
      state = .began
    } else {
      state = .changed
    }
    guard let axis else { return }
    let dt = max(0.001, touch.timestamp - lastTime)
    let horizontal = axis == .drawer || axis == .dock
    velocity = (horizontal ? point.x - last.x : point.y - last.y) / dt
    config.moved(axis, horizontal ? dx : dy)
    last = point
    lastTime = touch.timestamp
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let axis, let point = touches.first?.location(in: marker) else {
      state = .failed
      return
    }
    let speed = (touches.first?.timestamp ?? lastTime) - lastTime < 0.12 ? velocity : 0
    let horizontal = axis == .drawer || axis == .dock
    config?.ended(axis, horizontal ? point.x - origin.x : point.y - origin.y, speed, false)
    state = .ended
  }
  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
    if let axis { config?.ended(axis, 0, 0, true) }
    state = .cancelled
  }
  override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool {
    // Scroll views begin tracking buttons before the axis is known. Keep receiving
    // the touch until the shell has either claimed its axis or failed.
    false
  }
  override func reset() {
    super.reset()
    axis = nil
    scrolls = []
    horizontalScroller = nil
    axisLockedHorizontal = false
    velocity = 0
  }
  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool {
    other is UIPanGestureRecognizer
  }
}
