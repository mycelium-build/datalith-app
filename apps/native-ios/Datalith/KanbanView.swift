import SwiftUI
import UIKit.UIGestureRecognizerSubclass

private enum BoardItem: Hashable {
  case tab(String)
  case column(String)
  case card(String)
}

private struct BoardFrames: PreferenceKey {
  static let defaultValue: [BoardItem: CGRect] = [:]
  static func reduce(value: inout [BoardItem: CGRect], nextValue: () -> [BoardItem: CGRect]) {
    value.merge(nextValue(), uniquingKeysWith: { _, latest in latest })
  }
}

extension View {
  fileprivate func boardFrame(_ item: BoardItem) -> some View {
    background {
      GeometryReader { geo in
        Color.clear.preference(
          key: BoardFrames.self, value: [item: geo.frame(in: .named("kanban"))])
      }
    }
  }
}

private final class BoardHold: UILongPressGestureRecognizer {
  // SwiftUI's button recognizer tracks from touch-down. Continue timing the hold
  // until the finger moves beyond allowableMovement or the long press begins.
  override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}

/// Keep the gesture on the board when edge-paging scrolls the source card offscreen.
private struct BoardPress: UIViewRepresentable {
  let accepts: (CGPoint) -> Bool
  let action: (UIGestureRecognizer.State, CGPoint) -> Void

  final class Marker: UIView, UIGestureRecognizerDelegate {
    var config: BoardPress?
    private lazy var press: UILongPressGestureRecognizer = {
      let press = BoardHold(target: self, action: #selector(handle(_:)))
      press.delegate = self
      return press
    }()

    private lazy var activation: UITapGestureRecognizer = {
      let tap = UITapGestureRecognizer(target: self, action: #selector(activateCard))
      // VoiceOver delivers an activation double-tap as one UIKit tap.
      tap.delegate = self
      return tap
    }()

    override func didMoveToWindow() {
      super.didMoveToWindow()
      press.view?.removeGestureRecognizer(press)
      window?.addGestureRecognizer(press)
      activation.view?.removeGestureRecognizer(activation)
      window?.addGestureRecognizer(activation)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      let point = touch.location(in: self)
      // On iPad the activation touch can land in the sidebar while VoiceOver
      // still has a card focused in the document pane.
      if gestureRecognizer === activation {
        guard let element = focusedCardElement(), let window else { return false }
        let frame = window.screen.coordinateSpace.convert(element.accessibilityFrame, to: self)
        return !frame.contains(point)
      }
      return bounds.contains(point) && !UIAccessibility.isVoiceOverRunning && config?.accepts(point) == true
    }

    private func focusedCardElement() -> NSObject? {
      guard UIAccessibility.isVoiceOverRunning, let window,
        let element = UIAccessibility.focusedElement(using: .notificationVoiceOver) as? NSObject,
        element.accessibilityTraits.contains(.button)
      else { return nil }
      let frame = window.screen.coordinateSpace.convert(element.accessibilityFrame, to: self)
      return config?.accepts(CGPoint(x: frame.midX, y: frame.midY)) == true ? element : nil
    }

    @objc private func activateCard() { _ = focusedCardElement()?.accessibilityActivate() }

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

private struct CardDrag {
  let row: BaseViewRow
  let origin: String
  let start: CGPoint
  var point: CGPoint
  var moved = false
}

struct KanbanView: View {
  let model: AppModel
  @Bindable var state: BasePresentation
  let snapshot: BaseViewSnapshot
  let path: String
  @Environment(\.horizontalSizeClass) private var sizeClass
  @AccessibilityFocusState(for: .voiceOver) private var focusedCard: String?
  @State private var selected: String?
  @State private var frames = BoardFrames.defaultValue
  @State private var drag: CardDrag?
  @State private var userScrolling = false
  @State private var moving = false

  private var current: String? { selected ?? snapshot.groups.first?.rawJson }
  private var secondary: Color { Color(uiColor: Theme.ui("secondary.background", fallback: .secondarySystemBackground)) }
  private var dropTarget: Color { Color(uiColor: Theme.ui("drop_target.background", fallback: Theme.primary.withAlphaComponent(0.2))) }

  var body: some View {
    GeometryReader { geo in
      let wide = sizeClass == .regular
      let width = geo.size.width
      ScrollViewReader { board in
        VStack(spacing: 0) {
          tabs { jump($0, board: board) }
          ScrollView(.horizontal) {
            HStack(spacing: wide ? 12 : 0) {
              ForEach(snapshot.groups, id: \.rawJson) { group in
                column(group, wide: wide)
                  .frame(width: wide ? 300 : width)
                  .id(BoardItem.column(group.rawJson))
              }
            }.scrollTargetLayout().padding(.horizontal, wide ? 12 : 0)
          }
          .scrollTargetBehavior(.viewAligned(limitBehavior: .alwaysByOne))
          .scrollIndicators(.hidden)
          .onScrollPhaseChange { _, phase in
            if phase == .interacting { userScrolling = true }
            if phase == .idle && userScrolling {
              userScrolling = false
              selected =
                snapshot.groups.min { a, b in
                  abs(frames[.column(a.rawJson)]?.minX ?? .infinity)
                    < abs(frames[.column(b.rawJson)]?.minX ?? .infinity)
                }?.rawJson
            }
          }
        }
        .background {
          BoardPress(
            accepts: { point in !model.drawer && !state.hasSheet && origin(at: point) != nil },
            action: { phase, point in press(phase, at: point, bounds: geo.size) }
          )
        }
        .coordinateSpace(name: "kanban")
        .onPreferenceChange(BoardFrames.self) { frames = $0 }
        .overlay(alignment: .topLeading) {
          if let drag, drag.moved, drag.row.card?.movable == true {
            Text(title(drag.row)).themeFont(.interface, .subheadline).fontWeight(.semibold).lineLimit(1)
              .padding(8).background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
              .shadow(radius: 3).position(x: drag.point.x, y: drag.point.y - 28)
              .allowsHitTesting(false).accessibilityHidden(true)
          }
        }
        .task(id: edge(width: width)) {
          let direction = edge(width: width)
          guard direction != 0 else { return }
          while !Task.isCancelled {
            do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
            guard let index = snapshot.groups.firstIndex(where: { $0.rawJson == current }),
              snapshot.groups.indices.contains(index + direction)
            else { return }
            jump(snapshot.groups[index + direction].rawJson, board: board)
          }
        }
        .onChange(of: snapshot.groups.map(\.rawJson), initial: true) { _, groups in
          if let current, !groups.contains(current) { selected = groups.first }
        }
        .onChange(of: selected) { _, destination in
          if let destination {
            withAnimation { board.scrollTo(BoardItem.column(destination), anchor: .leading) }
          }
        }
      }
    }
    .paneSheet(isPresented: $state.newCard) {
      if let current {
        NewCardSheet(column: current) { column, title in
          guard let service = model.service else { throw CocoaError(.fileNoSuchFile) }
          try await service.createCard(
            in: path, view: snapshot.view.name, column: column, title: title)
          state.revision += 1
        }
      }
    }
    .paneSheet(
      isPresented: Binding(
        get: { state.cardActions != nil }, set: { if !$0 { state.cardActions = nil } })
    ) {
      if let row = snapshot.rows.first(where: { $0.path == state.cardActions }) {
        ThemedList {
          Button("Open") {
            state.cardActions = nil
            open(row.path)
          }
          if row.card?.movable == true && snapshot.groups.count > 1 {
            themedSection("Move to…") {
              ForEach(
                snapshot.groups.filter { !rows($0).contains(where: { $0.path == row.path }) },
                id: \.rawJson
              ) { group in
                Button(group.label) { move(row, to: group.rawJson) }
                  .accessibilityIdentifier("kanban.move." + group.label)
              }
            }
          }
          // The card file's own actions, from the core, as its row's long press gives them.
          SurfaceHost(
            surface: Core.shared.store.sidebar.fileActions,
            dispatch: { action in
              state.cardActions = nil
              model.dispatch(action)
            },
            action: { .rowCommand(path: row.path, id: $0.command) })
        }.themedSheet().disabled(moving).presentationDetents([.medium, .large]).presentationDragIndicator(
          .visible)
      }
    }
  }

  private func jump(_ id: String, board: ScrollViewProxy) {
    if selected == id {
      withAnimation { board.scrollTo(BoardItem.column(id), anchor: .leading) }
    } else {
      selected = id
    }
  }

  private func edge(width: CGFloat) -> Int {
    guard let drag, drag.row.card?.movable == true, drag.moved, drag.point.x >= 0,
      drag.point.x <= width
    else { return 0 }
    if drag.point.x < 32 { return -1 }
    if drag.point.x > width - 32 { return 1 }
    return 0
  }

  private func tabs(choose: @escaping (String) -> Void) -> some View {
    ScrollViewReader { reader in
      ScrollView(.horizontal) {
        HStack(spacing: 4) {
          ForEach(snapshot.groups, id: \.rawJson) { group in
            let active = group.rawJson == current
            Button {
              choose(group.rawJson)
            } label: {
              Text("\(group.label) (\(group.count))").themeFont(.headings, .subheadline).fontWeight(.semibold)
                .foregroundStyle(active ? Theme.ink : Theme.muted)
                .padding(.horizontal, 8).frame(minHeight: 44)
                .background(target == group.rawJson ? dropTarget : Color.clear)
                .overlay(alignment: .bottom) {
                  if active { Theme.accent.frame(height: 2) }
                }.contentShape(Rectangle())
            }.accessibilityIdentifier("kanban.tab." + group.label)
              .accessibilityAddTraits(active ? .isSelected : [])
              .boardFrame(.tab(group.rawJson)).id(group.rawJson)
          }
        }.padding(.horizontal, 8)
      }.scrollIndicators(.hidden)
        .onChange(of: current) { _, id in
          if let id { withAnimation { reader.scrollTo(id, anchor: .center) } }
        }
    }
  }

  private func rows(_ group: BaseGroup) -> ArraySlice<BaseViewRow> {
    let start = Int(group.start)
    return snapshot.rows[start..<start + Int(group.count)]
  }

  private func column(_ group: BaseGroup, wide: Bool) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if wide {
        Text("\(group.label) (\(group.count))").themeFont(.headings, .subheadline).fontWeight(.semibold)
          .foregroundStyle(Theme.muted).padding([.top, .horizontal], 8)
      }
      ScrollView {
        LazyVStack(spacing: 8) {
          ForEach(rows(group), id: \.path) { row in
            let fields = (row.card?.fields ?? []).flatMap { index in
              [snapshot.columns[Int(index)].label, row.cells[Int(index)].display]
            }
            Button {
              if UIAccessibility.isVoiceOverRunning, let focusedCard {
                open(focusedCard)
              } else if !model.rowTouchMoved && drag == nil && state.cardActions == nil && !moving {
                open(row.path)
              }
            } label: {
              card(row)
            }.buttonStyle(.plain).pointerHighlight()
              .accessibilityElement(children: .combine)
              .accessibilityLabel(([title(row)] + fields).joined(separator: ", "))
              .accessibilityAddTraits(.isButton)
              .accessibilityIdentifier("kanban.card." + row.path)
              .accessibilityFocused($focusedCard, equals: row.path)
              .accessibilityAction(.default) { open(row.path) }
              .accessibilityAction(named: Text(Core.shared.store.sidebar.rowLongPress)) {
                state.cardActions = row.path
              }
              .boardFrame(.card(row.path))
          }
        }.padding(8)
      }
    }.background(
      target == group.rawJson ? dropTarget : secondary, in: RoundedRectangle(cornerRadius: 6)
    )
    .overlay { RoundedRectangle(cornerRadius: 6).strokeBorder(Theme.border) }
    .padding(.horizontal, wide ? 0 : 8).padding(.vertical, 8)
    .boardFrame(.column(group.rawJson))
  }

  private func title(_ row: BaseViewRow) -> String {
    if let name = row.card?.name, !name.isEmpty { return name }
    return row.name
  }

  private func card(_ row: BaseViewRow) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if let cover = row.card?.cover {
        BaseCover(service: model.service, path: cover).aspectRatio(1.5, contentMode: .fit)
      }
      VStack(alignment: .leading, spacing: 6) {
        Text(title(row)).themeFont().fontWeight(.semibold)
        ForEach(row.card?.fields ?? [], id: \.self) { index in
          VStack(alignment: .leading, spacing: 1) {
            Text(snapshot.columns[Int(index)].label).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
            Text(row.cells[Int(index)].display).themeFont(.interface, .subheadline)
          }
        }
      }.lineLimit(nil).fixedSize(horizontal: false, vertical: true).padding(8)
    }.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
      .background(Theme.canvas).clipShape(RoundedRectangle(cornerRadius: 6)).contentShape(
        Rectangle())
  }

  private func destination(at point: CGPoint) -> String? {
    for group in snapshot.groups where frames[.tab(group.rawJson)]?.contains(point) == true {
      return group.rawJson
    }
    return snapshot.groups.first { frames[.column($0.rawJson)]?.contains(point) == true }?.rawJson
  }

  private var target: String? {
    guard let drag, drag.row.card?.movable == true, drag.moved,
      let id = destination(at: drag.point), id != drag.origin
    else { return nil }
    return id
  }

  private func origin(at point: CGPoint) -> (BaseGroup, BaseViewRow)? {
    guard let group = snapshot.groups.first(where: { frames[.column($0.rawJson)]?.contains(point) == true }),
      let row = rows(group).first(where: { frames[.card($0.path)]?.contains(point) == true })
    else { return nil }
    return (group, row)
  }

  private func press(_ phase: UIGestureRecognizer.State, at point: CGPoint, bounds: CGSize) {
    switch phase {
    case .began:
      guard let (group, row) = origin(at: point) else { return }
      drag = CardDrag(row: row, origin: group.rawJson, start: point, point: point)
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
    case .changed:
      guard var card = drag else { return }
      card.point = point
      if hypot(point.x - card.start.x, point.y - card.start.y) >= 8 { card.moved = true }
      drag = card
    case .ended:
      defer { drag = nil }
      guard let card = drag else { return }
      if !card.moved {
        state.cardActions = card.row.path
      } else if card.row.card?.movable == true, CGRect(origin: .zero, size: bounds).contains(point),
        let id = destination(at: point), id != card.origin
      {
        move(card.row, to: id)
      }
    case .cancelled, .failed: drag = nil
    default: break
    }
  }

  private func open(_ path: String) { Task { await model.navigate(path, via: .follow) } }

  private func move(_ row: BaseViewRow, to column: String) {
    guard let service = model.service, !moving else { return }
    moving = true
    Task {
      defer { moving = false }
      do {
        let newPath = try await service.moveCard(
          in: path, view: snapshot.view.name, card: row.path, column: column)
        guard model.service === service else { return }
        if newPath != row.path { model.remapPaths(from: row.path, to: newPath) }
        selected = column
        state.cardActions = nil
        state.revision += 1
      } catch { model.showToast(fileMessage(error)) }
    }
  }
}

private struct NewCardSheet: View {
  // Keep the destination the user chose if a catalog change removes that column.
  @State var column: String
  let create: (String, String) async throws -> Void
  @State private var title = ""
  @State private var error: String?
  @State private var saving = false
  @FocusState private var focused: Bool
  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    VStack(alignment: .leading) {
      TextField("Title", text: $title).textFieldStyle(.roundedBorder)
        .focused($focused).accessibilityIdentifier("kanban.title")
        .onSubmit {
          guard !saving else { return }
          let submitted = title
          saving = true
          Task {
            defer {
              saving = false
              focused = true
            }
            do {
              try await create(column, submitted)
              if title == submitted { title = "" }
              error = nil
            } catch { self.error = fileMessage(error) }
          }
        }
      if let error { Text(error).themeFont(.interface, .footnote).foregroundStyle(Theme.danger) }
    }.padding().themedSheet().presentationDetents(
      typeSize.isAccessibilitySize ? [.medium, .large] : [.height(110), .medium]
    )
    .presentationDragIndicator(.visible).onAppear { focused = true }
  }
}
