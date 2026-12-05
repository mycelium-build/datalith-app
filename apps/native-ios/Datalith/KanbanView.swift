import SwiftUI

/// What a board's drag looks for under the finger: a column's tab, a column, a card.
enum BoardItem: Hashable {
  case tab(String)
  case column(String)
  case card(String)
}

struct BoardFrames: PreferenceKey {
  static let defaultValue: [BoardItem: CGRect] = [:]
  static func reduce(value: inout [BoardItem: CGRect], nextValue: () -> [BoardItem: CGRect]) {
    value.merge(nextValue(), uniquingKeysWith: { _, latest in latest })
  }
}

extension View {
  fileprivate func boardFrame(_ item: BoardItem) -> some View {
    background {
      GeometryReader { geo in
        Color.clear.preference(key: BoardFrames.self, value: [item: geo.frame(in: .named("board"))])
      }
    }
  }
}

/// The board's hold: it keeps timing while the card's button tracks the touch.
final class BoardHold: UILongPressGestureRecognizer {
  override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}

/// A long press on a card, on the window: it outlives the card when edge paging scrolls it away.
struct BoardPress: UIViewRepresentable {
  let accepts: (CGPoint) -> Bool
  let action: (UIGestureRecognizer.State, CGPoint) -> Void

  final class Marker: UIView, UIGestureRecognizerDelegate {
    var config: BoardPress?
    private lazy var press: UILongPressGestureRecognizer = {
      let press = BoardHold(target: self, action: #selector(handle(_:)))
      press.delegate = self
      return press
    }()

    override func didMoveToWindow() {
      super.didMoveToWindow()
      press.view?.removeGestureRecognizer(press)
      window?.addGestureRecognizer(press)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      // VoiceOver moves a card with the card's actions (its sheet's Move to…).
      let point = touch.location(in: self)
      return bounds.contains(point) && !UIAccessibility.isVoiceOverRunning && config?.accepts(point) == true
    }

    @objc private func handle(_ press: UILongPressGestureRecognizer) {
      config?.action(press.state, press.location(in: self))
    }
  }

  func makeUIView(context: Context) -> Marker {
    let view = Marker()
    view.isUserInteractionEnabled = false
    return view
  }

  func updateUIView(_ view: Marker, context: Context) { view.config = self }
}

/// A card held: where it comes from and where the finger is.
struct CardDrag {
  let row: BaseRowView
  let origin: String
  let start: CGPoint
  var point: CGPoint
  var moved = false
}

/// A board: its columns as pages with their tabs, cards as in Cards. A tap opens a card; a long
/// press gives its sheet (Move to…, its file's actions); a long press then a drag onto a tab or a
/// column moves the card there, as Move to… does (`KanbanCardMoved`). Held at the screen's edge, a
/// card pages the board. The column shown is the core's New card column.
struct KanbanView: View {
  let grid: BaseGrid
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @State private var page: String?
  @State private var frames = BoardFrames.defaultValue
  @State private var drag: CardDrag?
  /// When the last hold ended: the card's button may report its tap just after.
  @State private var released = Date.distantPast
  @Environment(\.horizontalSizeClass) private var sizeClass

  /// The column the core shows: a card moved there, the one shown last.
  private var current: String? { page ?? grid.column ?? grid.groups.first?.key }

  var body: some View {
    let wide = sizeClass == .regular
    GeometryReader { geo in
      VStack(spacing: 0) {
        ScrollView(.horizontal) {
          HStack(spacing: 4) {
            ForEach(grid.groups, id: \.key) { group in
              let active = group.key == current
              Button {
                page = group.key
              } label: {
                Text(group.title ?? group.heading ?? String()).themeFont(.headings, .subheadline).fontWeight(.semibold)
                  .foregroundStyle(active ? Theme.ink : Theme.muted)
                  .padding(.horizontal, 8).frame(minHeight: 44)
                  .background(target == group.key ? Theme.accent.opacity(0.2) : Color.clear)
                  .overlay(alignment: .bottom) { if active { Theme.accent.frame(height: 2) } }
                  .contentShape(Rectangle())
              }
              .accessibilityIdentifier("kanban.tab." + (group.heading ?? ""))
              .accessibilityAddTraits(active ? .isSelected : [])
              .boardFrame(.tab(group.key))
            }
          }.padding(.horizontal, 8)
        }.scrollIndicators(.hidden)
        ScrollView(.horizontal) {
          LazyHStack(alignment: .top, spacing: wide ? 12 : 0) {
            ForEach(grid.groups, id: \.key) { group in
              ScrollView {
                LazyVStack(spacing: 8) {
                  ForEach(group.rows, id: \.path) { row in
                    Card(
                      row: row, base: base, frame: frame, dispatch: dispatch, key: "kanban.card.", hold: false,
                      opens: { drag == nil && Date.now.timeIntervalSince(released) > 0.5 })
                      .opacity(drag?.moved == true && drag?.row.path == row.path ? 0.4 : 1)
                      .boardFrame(.card(row.path))
                  }
                }.padding(8)
              }
              .containerRelativeFrame(.horizontal) { length, _ in wide ? min(300, length) : length }
              .background(
                target == group.key ? Theme.accent.opacity(0.2) : Theme.panel.opacity(0.5),
                in: RoundedRectangle(cornerRadius: 6)
              )
              .boardFrame(.column(group.key))
              .id(group.key)
            }
          }
          .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned(limitBehavior: .alwaysByOne))
        .scrollPosition(id: $page)
        .scrollIndicators(.hidden)
      }
      .background {
        BoardPress(
          accepts: { origin(at: $0) != nil },
          action: { phase, point in press(phase, at: point, bounds: geo.size) }
        )
      }
      .coordinateSpace(name: "board")
      .onPreferenceChange(BoardFrames.self) { frames = $0 }
      .overlay(alignment: .topLeading) {
        if let drag, drag.moved, drag.row.movable {
          Text(drag.row.title).themeFont(.interface, .subheadline).fontWeight(.semibold).lineLimit(1)
            .padding(8).background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
            .shadow(radius: 3).position(x: drag.point.x, y: drag.point.y - 28)
            .allowsHitTesting(false).accessibilityHidden(true)
        }
      }
      .task(id: edge(width: geo.size.width)) {
        let direction = edge(width: geo.size.width)
        guard direction != 0 else { return }
        while !Task.isCancelled {
          do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
          guard let index = grid.groups.firstIndex(where: { $0.key == current }),
            grid.groups.indices.contains(index + direction)
          else { return }
          withAnimation { page = grid.groups[index + direction].key }
        }
      }
    }
    .onChange(of: current, initial: true) { _, key in
      if let key { dispatch(.kanbanColumnShown(column: key)) }
    }
    .onChange(of: grid.column) { _, column in
      if let column, column != page { withAnimation { page = column } }
    }
  }

  /// The edge the held card pages towards: -1 at the leading edge, 1 at the trailing one.
  private func edge(width: CGFloat) -> Int {
    guard let drag, drag.row.movable, drag.moved, drag.point.x >= 0, drag.point.x <= width else { return 0 }
    if drag.point.x < 32 { return -1 }
    if drag.point.x > width - 32 { return 1 }
    return 0
  }

  /// The column under `point`: a tab first, then a column shown.
  private func destination(at point: CGPoint) -> String? {
    if let group = grid.groups.first(where: { frames[.tab($0.key)]?.contains(point) == true }) {
      return group.key
    }
    return grid.groups.first { frames[.column($0.key)]?.contains(point) == true }?.key
  }

  /// The column a held card would go to now, other than its own.
  private var target: String? {
    guard let drag, drag.row.movable, drag.moved, let key = destination(at: drag.point), key != drag.origin
    else { return nil }
    return key
  }

  /// The card under `point`, with its column.
  private func origin(at point: CGPoint) -> (BaseGroupView, BaseRowView)? {
    guard let group = grid.groups.first(where: { frames[.column($0.key)]?.contains(point) == true }),
      let row = group.rows.first(where: { frames[.card($0.path)]?.contains(point) == true })
    else { return nil }
    return (group, row)
  }

  private func press(_ phase: UIGestureRecognizer.State, at point: CGPoint, bounds: CGSize) {
    if phase == .began {
      guard let (group, row) = origin(at: point) else { return }
      drag = CardDrag(row: row, origin: group.key, start: point, point: point)
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
    } else if phase == .changed {
      guard var card = drag else { return }
      card.point = point
      if hypot(point.x - card.start.x, point.y - card.start.y) >= 8 { card.moved = true }
      drag = card
    } else if phase == .ended {
      defer {
        drag = nil
        released = .now
      }
      guard let card = drag else { return }
      if !card.moved {
        dispatch(.baseRowLongPressed(path: card.row.path))
      } else if card.row.movable, CGRect(origin: .zero, size: bounds).contains(point),
        let key = destination(at: point), key != card.origin
      {
        dispatch(.kanbanCardMoved(row: card.row.path, column: key))
      }
    } else if phase == .cancelled || phase == .failed {
      drag = nil
      released = .now
    }
  }
}
