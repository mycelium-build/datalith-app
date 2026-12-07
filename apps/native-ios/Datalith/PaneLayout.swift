import CoreGraphics

/// The hinge of a foldable (`UIHinge.status`, iOS 27.1): no hinge, closed, half open, or open flat.
enum FoldState { case unavailable, closed, partial, flat }

/// How the window is laid out.
/// - `drawer`: one pane; the sidebar is a drawer over it (a phone or a Duo closed, upright; a Duo
///   open flat upright, its fold level; a narrow iPad window).
/// - `columns`: one flat surface wide enough for both: the sidebar docked beside the content, and
///   hidden or shown again by the content bar's toggle or a horizontal swipe (an iPad, a Duo open
///   flat sideways, a phone or a Duo closed turned sideways at the smaller text sizes).
/// - `book`: half open with the fold upright: the sidebar on the left half, the content on the right.
/// - `tabletop`: half open with the fold level: the content on the upper half; the lower half holds
///   the sidebar, or the keyboard while something is typed (the editor's keyboard bar then ends the
///   upper half, clear of the fold). The
///   native app's tabletop layout (`origin/feat/native-ios` PaneLayout.swift:35-41).
enum PanePosture { case drawer, columns, book, tabletop }

/// Where the shell's panes go, as the GPUI port laid them out (`Fold`, `Panes`, `wide_layout`), a
/// pure function of what the window reports. Rectangles are in the shell's safe-area coordinate
/// space; the reported division includes the system margins for interactive content. Half open,
/// each pane keeps its own half and nothing lies across the fold.
struct PaneLayout: Equatable {
  let posture: PanePosture
  let content: CGRect
  /// The sidebar's frame: docked beside or under the content, or the drawer's when `drawer`;
  /// empty when it is hidden or the keyboard has its half.
  let sidebar: CGRect
  /// The person may hide the docked sidebar (the content bar's toggle): it shares one flat
  /// surface with the content. Half open, each pane keeps its half and there is no toggle.
  let hideable: Bool
  /// In `tabletop` while a note is edited: where its keyboard bar goes, at the bottom of the upper
  /// half, `hingeGap` clear of the fold.
  let keyboardBar: CGRect?

  var wide: Bool { posture != .drawer }

  /// Sheets open over the content's own pane when the posture splits the screen.
  var presentationPane: CGRect? {
    switch posture {
    case .tabletop, .book: content
    case .columns, .drawer: nil
    }
  }

  /// The least shorter side of a tablet's window, in points: about 590 on a Duo open sideways,
  /// 669 upright, 744 on an iPad mini; a phone's is at most about 440, a Duo closed's 466.
  static let tablet: CGFloat = 500
  /// The width two columns need, in body text sizes.
  static let twoColumns: CGFloat = 44
  /// The docked sidebar's width, in body text sizes, and at most this share of the window.
  static let sidebarRems: CGFloat = 17
  static let sidebarShare: CGFloat = 0.4
  /// The least docked width, room for the sidebar toolbar's four buttons, and at most this share.
  static let sidebarFloor: CGFloat = 280
  static let floorShare: CGFloat = 0.6

  /// The docked sidebar's width in a window `width` wide: 17 body sizes, at most 40% of the
  /// window, never narrower than its toolbar (280 points, or 60% of a narrower window).
  static func dockWidth(_ width: CGFloat, rem: CGFloat) -> CGFloat {
    max(min(sidebarRems * rem, sidebarShare * width), min(sidebarFloor, floorShare * width)).rounded()
  }

  /// The keyboard bar's height (`EditorToolbar`).
  static let barHeight: CGFloat = 48
  /// What the keyboard bar keeps clear of the fold, beyond the division's own margins for
  /// interactive content: keys near the curve are hard to tap.
  static let hingeGap: CGFloat = 16

  /// Whether a flat window docks the sidebar beside the content. `width` is the window's,
  /// `shorter` its shorter side, `rem` the body text size. A tablet's window (an iPad, a Duo open
  /// flat) always docks it, at every text size: the dock narrows as the text grows, it never
  /// goes. A phone turned sideways docks it while its text leaves room for two columns.
  static func docks(width: CGFloat, shorter: CGFloat, rem: CGFloat) -> Bool {
    width >= min(tablet, shorter) && (shorter >= tablet || width >= twoColumns * rem)
  }

  /// - `size`: the shell's safe area; `window`: the whole window, its bars included, whose
  ///   top-left corner is `origin` in the shell's space (minus the safe area's leading and top
  ///   insets). The keyboard shrinks the safe area, never the window.
  /// - `rem`: the body text size (Dynamic Type), in points.
  /// - `hidden`: the content bar's toggle hid the docked sidebar.
  /// - `typing`: a text field has the software keyboard, or a note is in editing (its keys keep
  ///   the lower half of a tabletop, a hardware keyboard too); `keyboardTop`, where the software
  ///   keyboard starts in the shell's space (nil when none is over the shell).
  /// - `editorBar`: the note editor has the keyboard, with its keyboard bar.
  /// - `fold`, `division`: the hinge's state and the window's division (the hinge's band), if any.
  /// - `columns`: the core's layout class is wide whatever the window (the parity walk's step).
  init(size: CGSize, window: CGSize, origin: CGPoint = .zero, rem: CGFloat, hidden: Bool,
       typing: Bool = false,
       keyboardTop: CGFloat? = nil, editorBar: Bool = false, fold: FoldState,
       division: CGRect?, columns: Bool = false) {
    let bounds = CGRect(origin: .zero, size: size)
    var content = bounds
    var sidebar = CGRect.zero
    var bar: CGRect?
    let screen = CGRect(origin: origin, size: window)
    if fold == .partial, let hinge = Self.hinge(window: screen, division: division) {
      hideable = false
      if hinge.height > hinge.width {
        posture = .book
        sidebar = CGRect(x: 0, y: 0, width: hinge.minX, height: size.height)
        content.origin.x = hinge.maxX
        content.size.width = size.width - hinge.maxX
      } else {
        posture = .tabletop
        content.size.height = min(hinge.minY, size.height)
        if typing {
          // The lower half is the keyboard's.
          if editorBar {
            // On the upper half, under the note, `hingeGap` clear of the fold. The Duo opens its
            // keyboard from the fold's top edge, and its keys with their predictive row fill the
            // lower half: no room is left there, and the person keeps their keyboard settings.
            // A keyboard over the fold (no hinge under it) keeps the bar right above it.
            let keyboard = min(keyboardTop ?? size.height, window.height + origin.y)
            let y = min(keyboard, hinge.minY - Self.hingeGap) - Self.barHeight
            bar = CGRect(x: 0, y: y, width: size.width, height: Self.barHeight)
            content.size.height = min(hinge.minY, y, size.height)
          }
        } else {
          sidebar = CGRect(
            x: 0, y: hinge.maxY, width: size.width, height: max(0, size.height - hinge.maxY))
        }
      }
    } else if !columns, fold == .flat, let hinge = Self.hinge(window: screen, division: division),
      hinge.width > hinge.height
    {
      // A Duo open flat, upright (its fold level): the sidebar is a drawer over the content.
      posture = .drawer
      hideable = false
      sidebar = CGRect(x: 0, y: 0, width: min(320, size.width * 0.85), height: size.height)
    } else if columns
      || Self.docks(width: window.width, shorter: min(window.width, window.height), rem: rem)
    {
      posture = .columns
      hideable = true
      if !hidden {
        let width = Self.dockWidth(size.width, rem: rem)
        sidebar = CGRect(x: 0, y: 0, width: width, height: size.height)
        content.origin.x = width
        content.size.width -= width
      }
    } else {
      posture = .drawer
      hideable = false
      sidebar = CGRect(x: 0, y: 0, width: min(320, size.width * 0.85), height: size.height)
    }
    self.content = content
    self.sidebar = sidebar
    keyboardBar = bar
  }

  /// The hinge's band across the window: the window's division, or, when the system gives none,
  /// a line across the middle of the window's longer side (where a foldable folds). The window,
  /// not the safe area, which the keyboard shrinks.
  private static func hinge(window: CGRect, division: CGRect?) -> CGRect? {
    guard window.width > 0, window.height > 0 else { return nil }
    let band = division ?? (window.width > window.height
      ? CGRect(x: window.midX, y: window.minY, width: 0, height: window.height)
      : CGRect(x: window.minX, y: window.midY, width: window.width, height: 0))
    // A zero-thick line still splits the panes: compare its edges, not an intersection's area.
    guard band.minX <= window.maxX, band.maxX >= window.minX, band.minY <= window.maxY,
      band.maxY >= window.minY
    else { return nil }
    return band.intersection(window)
  }

}
