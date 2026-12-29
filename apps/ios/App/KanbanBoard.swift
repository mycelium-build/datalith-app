import SwiftUI

struct KanbanBoard<Card: View>: View {
  let sections: [BaseSection]
  let place: BasePlace
  let request: BaseRequest
  let width: CGFloat
  let bottomInset: CGFloat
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
  @State private var pending: (row: BaseRecord, column: UInt32)?
  @State private var slot: CGRect = .zero
  @State private var pressed: String?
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
          .rotationEffect(.degrees(reduceMotion || pending != nil ? 0 : 2))
          .shadow(color: .black.opacity(0.35), radius: Tokens.fib13, y: Tokens.fib8)
          .offset(x: lift.point.x - lift.grip.x, y: lift.point.y - lift.grip.y)
          .allowsHitTesting(false)
          .accessibilityHidden(true)
      }
    }
    .coordinateSpace(name: board)
    .onChange(of: moving) { if !moving { pending = nil } }
    .task(id: edge) { await scroll(edge) }
    .onChange(of: ObjectIdentifier(request)) { lift = nil; pending = nil }
  }

  private func column(_ section: BaseSection, targeted: Bool) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib8) {
      HStack {
        Text(section.title).textStyle(.uiStrong)
        Text(section.rows.count.formatted()).foregroundStyle(Colors.textMuted)
      }.padding(.vertical, Tokens.fib8)
      ScrollView {
        VStack(spacing: Tokens.fib8) {
          if let pending, pending.column == section.board {
            Button { open(pending.row.path) } label: { card(pending.row) }
              .buttonStyle(TouchStyle(card: true))
              .opacity(lift == nil ? 1 : 0)
          } else if targeted, let lift {
            card(lift.row)
              .opacity(0.13)
              .accessibilityHidden(true)
              .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(board)) } action: { slot = $0 }
          }
          ForEach(section.rows, id: \.path) { row in
            if row.path != pending?.row.path { item(row, from: section.board) }
          }
        }
      }
      .animation(reduceMotion ? nil : Feedback.quick, value: targeted)
      .modifier(BaseScroll(view: section.id, horizontal: false, offset: place.columns[section.id] ?? 0) {
        place.scroll(section.id, to: $0)
      })
      if writable, let column = section.board, let target = request.boardColumn(column: column) {
        if let reason = target.createReason {
          Text(reason).textStyle(.caption).foregroundStyle(Colors.textMuted)
        } else {
          Button { create(column) } label: {
            Label { Text("New") } icon: { PixelIcon(.plus) }
              .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
              .contentShape(Rectangle())
          }
          .buttonStyle(TouchStyle())
          .foregroundStyle(Colors.text)
        }
      }
    }
    .padding(.bottom, bottomInset)
    .padding([.horizontal, .top], Tokens.fib8).frame(width: columnWidth, alignment: .leading)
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
        .scaleEffect(pressed == row.path && !reduceMotion ? 0.97 : 1)
        .animation(reduceMotion ? nil : Feedback.quick, value: pressed)
        .opacity(lift?.row.path == row.path ? 0.25 : 1)
        .gesture(CardHold(board: board, press: { down in
          if down { pressed = row.path }
          else if pressed == row.path { pressed = nil }
        }) { state, point, grip in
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
      Button { open(row.path) } label: { card(row) }.buttonStyle(TouchStyle(card: true))
    }
  }

  private func handle(_ state: UIGestureRecognizer.State, point: CGPoint, grip: CGPoint,
                      row: BaseRecord, choices: [UInt32]) {
    switch state {
    case .began:
      guard !moving else { return }
      pressed = nil
      Feedback.lift()
      slot = .zero
      lift = Lift(row: row, choices: Set(choices), grip: grip, start: point, point: point)
    case .ended:
      if let lift { drop(lift) }
    case .changed:
      guard var current = lift else { return }
      let previous = destination
      current.update(point)
      if hypot(point.x - current.start.x, point.y - current.start.y) > CardHold.slop { current.moved = true }
      lift = current
      if let destination, destination != previous { Feedback.select() }
    default: lift = nil
    }
  }

  private func drop(_ current: Lift) {
    guard let column = destination else {
      lift = nil
      if !current.moved { menu = current.row.path }
      return
    }
    Feedback.tick()
    var landing = current
    landing.moved = false
    let x = Tokens.marginIos + Tokens.fib8 + CGFloat(column) * (columnWidth + Tokens.fib13) - offset
    let origin = CGPoint(x: x, y: slot.isEmpty ? Tokens.rowIos : slot.minY)
    landing.point = CGPoint(x: origin.x + current.grip.x, y: origin.y + current.grip.y)
    let spring = Spring(duration: 0.24, bounce: 0.15)
    let velocity = current.speed(toward: landing.point)
    withAnimation(reduceMotion ? nil : .interpolatingSpring(spring, initialVelocity: velocity),
      completionCriteria: .logicallyComplete) {
      lift = landing
    } completion: {
      if lift?.row.path == current.row.path { lift = nil }
    }
    pending = (current.row, column)
    move(current.row, column)
  }

  private var destination: UInt32? {
    guard pending == nil, let lift, lift.moved else { return nil }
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
    let start = CACurrentMediaTime()
    var last = start
    while !Task.isCancelled {
      do { try await Task.sleep(for: .milliseconds(16)) } catch { return }
      let now = CACurrentMediaTime()
      let elapsed = now - last
      last = now
      let speed = 540 * min(1, (now - start) / 0.85)
      let next = min(max(0, limit), max(0, x + direction * speed * elapsed))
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
  var timestamp = CACurrentMediaTime()
  var velocity: CGPoint = .zero

  mutating func update(_ next: CGPoint) {
    let now = CACurrentMediaTime()
    let elapsed = now - timestamp
    if elapsed > 0.08 { velocity = .zero }
    else if elapsed > 0.002 && next != point {
      velocity = CGPoint(x: (next.x - point.x) / elapsed, y: (next.y - point.y) / elapsed)
    }
    timestamp = now
    point = next
  }

  func speed(toward target: CGPoint) -> CGFloat {
    let dx = target.x - point.x
    let dy = target.y - point.y
    return (velocity.x * dx + velocity.y * dy) / max(1, dx * dx + dy * dy)
  }
}

private struct CardHold: UIGestureRecognizerRepresentable {
  static let slop: CGFloat = 8
  let board: Namespace.ID
  let press: (Bool) -> Void
  let handle: (UIGestureRecognizer.State, CGPoint, CGPoint) -> Void

  func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
    let hold = PressRecognizer()
    hold.press = press
    hold.minimumPressDuration = 0.38
    hold.allowableMovement = Self.slop
    return hold
  }

  func handleUIGestureRecognizerAction(_ hold: UILongPressGestureRecognizer, context: Context) {
    handle(hold.state, context.converter.location(in: .named(board)), context.converter.localLocation)
  }
}

private final class PressRecognizer: UILongPressGestureRecognizer {
  var press: ((Bool) -> Void)?

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    super.touchesBegan(touches, with: event)
    press?(true)
  }

  override func reset() {
    super.reset()
    press?(false)
  }
}
