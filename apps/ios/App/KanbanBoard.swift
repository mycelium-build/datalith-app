import SwiftUI

struct KanbanBoard<Card: View>: View {
  let sections: [BaseSection]
  let place: BasePlace
  let request: BaseRequest
  let width: CGFloat
  let wide: Bool
  let destinations: [UInt32: [UInt32]]
  let writable: Bool
  let moving: Bool
  let card: (BaseRecord) -> Card
  let open: (String) -> Void
  let create: (UInt32) -> Void
  let move: (BaseRecord, UInt32) -> Void

  private var columnWidth: CGFloat {
    guard wide else { return width * 0.78 }
    let count = CGFloat(max(1, sections.count))
    return max(178, (width - 2 * Tokens.marginIos - (count - 1) * Tokens.fib13) / count)
  }

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Namespace private var board
  @State private var position = ScrollPosition(x: 0)
  @State private var offset: CGFloat = 0
  @State private var lift: Lift?
  @State private var menu: String?

  var body: some View {
    let target = destination
    let initialX = place.horizontal
    ScrollView(.horizontal) {
      HStack(alignment: .top, spacing: Tokens.fib13) {
        ForEach(sections) { section in
          column(section, targeted: target != nil && section.board == target)
        }
      }
      .scrollTargetLayout()
      .padding(.horizontal, Tokens.marginIos)
    }
    .scrollTargetBehavior(.viewAligned(limitBehavior: .alwaysByOne))
    .scrollPosition($position)
    .onChange(of: ObjectIdentifier(place), initial: true) { position.scrollTo(x: initialX) }
    .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.x } action: { _, x in
      offset = x
      place.scrollX(max(0, x))
    }
    .overlay(alignment: .topLeading) {
      if let lift {
        card(lift.row)
          .frame(width: columnWidth - 2 * Tokens.fib8)
          .rotationEffect(.degrees(reduceMotion ? 0 : 2))
          .shadow(color: .black.opacity(0.35), radius: Tokens.fib13, y: Tokens.fib8)
          .offset(x: lift.point.x - lift.grip.x, y: lift.point.y - lift.grip.y)
          .allowsHitTesting(false)
          .accessibilityHidden(true)
      }
    }
    .coordinateSpace(name: board)
    .allowsHitTesting(!moving)
    .onChange(of: moving) { if !moving { lift = nil } }
    .task(id: edge) { await scroll(edge) }
    .onChange(of: ObjectIdentifier(request)) { lift = nil }
  }

  private func column(_ section: BaseSection, targeted: Bool) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib8) {
      HStack {
        Text(section.title).textStyle(.uiStrong)
        Text(section.rows.count.formatted()).foregroundStyle(Colors.textMuted)
      }.padding(.vertical, Tokens.fib8)
      ScrollView {
        VStack(spacing: Tokens.fib8) {
          ForEach(section.rows, id: \.path) { row in
            item(row, from: section.board)
          }
        }
      }
      .modifier(BaseScroll(view: section.id, horizontal: false, offset: place.columns[section.id] ?? 0) {
        place.scroll(section.id, to: $0)
      })
      if writable, let column = section.board, let target = request.boardColumn(column: column) {
        if let reason = target.createReason {
          Text(reason).textStyle(.caption).foregroundStyle(Colors.textMuted)
        } else {
          Button { create(column) } label: { Label { Text("New") } icon: { PixelIcon(.plus) } }
            .frame(minHeight: Tokens.rowIos)
        }
      }
    }
    .padding(Tokens.fib8).frame(width: columnWidth, alignment: .leading)
    .background(Colors.surfaceSunken)
    .overlay {
      if targeted {
        Rectangle().fill(Colors.accent.opacity(0.12))
          .strokeBorder(Colors.accent, lineWidth: Tokens.focusWidth)
          .allowsHitTesting(false)
      }
    }
  }

  @ViewBuilder private func item(_ row: BaseRecord, from source: UInt32?) -> some View {
    if let choices = destinations[row.index], !choices.isEmpty {
      let actions = ForEach(sections) { section in
        if let column = section.board {
          if column == source {
            Button("✓ \(section.title)") { menu = nil }
          } else if choices.contains(column) {
            Button("Move to \(section.title)") { move(row, column) }
          }
        }
      }
      card(row)
        .contentShape(Rectangle())
        .opacity(lift?.row.path == row.path ? 0.25 : 1)
        .gesture(CardHold(board: board) { state, point, grip in
          handle(state, point: point, grip: grip, row: row, choices: choices)
        })
        .onTapGesture { open(row.path) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .confirmationDialog("Move to", isPresented: Binding(
          get: { menu == row.path }, set: { if !$0 { menu = nil } }
        )) {
          Button("Open") { open(row.path) }
          actions
        }
        .accessibilityActions { actions }
    } else {
      Button { open(row.path) } label: { card(row) }.buttonStyle(.plain)
    }
  }

  private func handle(_ state: UIGestureRecognizer.State, point: CGPoint, grip: CGPoint,
                      row: BaseRecord, choices: [UInt32]) {
    switch state {
    case .began:
      lift = Lift(row: row, choices: Set(choices), grip: grip, start: point, point: point)
    case .changed, .ended:
      guard var current = lift else { return }
      current.point = point
      if hypot(point.x - current.start.x, point.y - current.start.y) > CardHold.slop { current.moved = true }
      lift = current
      if state == .ended {
        // Keep the lifted card in place until the refreshed board supplies its sorted row.
        if let destination { move(row, destination) }
        else {
          lift = nil
          if !current.moved { menu = row.path }
        }
      }
    default: lift = nil
    }
  }

  private var destination: UInt32? {
    guard let lift, lift.moved else { return nil }
    let x = lift.point.x + offset - Tokens.marginIos
    let stride = columnWidth + Tokens.fib13
    let index = Int(floor(x / stride))
    guard sections.indices.contains(index), x - CGFloat(index) * stride <= columnWidth,
      let column = sections[index].board, lift.choices.contains(column) else { return nil }
    return column
  }

  private var edge: CGFloat {
    guard !moving, let lift, lift.moved else { return 0 }
    let zone: CGFloat = 46
    if lift.point.x < zone { return -1 }
    if lift.point.x > width - zone { return 1 }
    return 0
  }

  private func scroll(_ direction: CGFloat) async {
    guard direction != 0 else { return }
    let limit = CGFloat(sections.count) * (columnWidth + Tokens.fib13) - Tokens.fib13 + 2 * Tokens.marginIos - width
    var x = offset
    var last = CACurrentMediaTime()
    while !Task.isCancelled {
      do { try await Task.sleep(for: .milliseconds(16)) } catch { return }
      let now = CACurrentMediaTime()
      let elapsed = now - last
      last = now
      let next = min(max(0, limit), max(0, x + direction * 540 * elapsed))
      guard next != x else { return }
      position.scrollTo(x: next)
      x = next
    }
  }
}

private struct Lift {
  let row: BaseRecord
  let choices: Set<UInt32>
  let grip: CGPoint
  let start: CGPoint
  var point: CGPoint
  var moved = false
}

private struct CardHold: UIGestureRecognizerRepresentable {
  static let slop: CGFloat = 8
  let board: Namespace.ID
  let handle: (UIGestureRecognizer.State, CGPoint, CGPoint) -> Void

  func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
    let hold = UILongPressGestureRecognizer()
    hold.minimumPressDuration = 0.38
    hold.allowableMovement = Self.slop
    return hold
  }

  func handleUIGestureRecognizerAction(_ hold: UILongPressGestureRecognizer, context: Context) {
    handle(hold.state, context.converter.location(in: .named(board)), context.converter.localLocation)
  }
}
