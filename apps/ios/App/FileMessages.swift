import SwiftUI

extension EnvironmentValues {
  @Entry var editingNotice: FileMessages?
  @Entry var drawerNotice: FileMessages?
}

struct FileMessagePlacement: ViewModifier {
  let layout: PanelLayout
  let editing: Bool
  let inDrawer: Bool
  let message: FileMessages?

  func body(content: Content) -> some View {
    content
      .environment(\.editingNotice, editing ? message : nil)
      .environment(\.drawerNotice, inDrawer ? message : nil)
    Color.clear
      .allowsHitTesting(false)
      .frame(width: layout.size.width, height: layout.size.height)
      .overlay(alignment: .bottom) {
        if !editing && !inDrawer { message?.padding(.bottom, Tokens.fib13) }
      }
  }
}

struct FileMessages: View {
  let notices: [FileNotice]
  let dismiss: (UUID) -> Void
  let undo: (FileChange, FileNotice) -> Void

  var body: some View {
    VStack(spacing: Tokens.fib5) {
      ForEach(notices) { item in
        FileMessage(message: item.text, dismiss: { dismiss(item.id) },
          undo: item.undo.map { option in { undo(option, item) } }, error: item.error, created: item.created)
      }
    }
  }
}

struct FileNotice: Identifiable {
  let id = UUID()
  let created = ContinuousClock.now
  let text: String
  var undo: FileChange?
  var closed: [NoteTabs.Closed] = []
  var error = false
}

struct FileMessage: View {
  let message: String
  let dismiss: () -> Void
  var undo: (() -> Void)?
  var error = false
  var created: ContinuousClock.Instant?
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var visible = false
  @State private var offset = CGSize.zero
  @State private var origin: CGSize?

  var body: some View {
    Motion(animatableData: offset.animatableData) { value in
      let position = CGSize(width: value.first, height: value.second)
      label
        .offset(x: position.width, y: position.height + (visible ? 0 : 14))
        .opacity(visible ? 1 - min(0.8, distance(position) / 160) : 0)
        .highPriorityGesture(swipe(from: position))
    }
    .transition(.opacity)
    .task(id: message) {
      withAnimation(animation) { visible = true }
      if error { Feedback.reject() }
      UIAccessibility.post(notification: .announcement, argument: message)
      let deadline = (created ?? .now) + .seconds(undo == nil && !error ? 5 : 8)
      try? await Task.sleep(until: deadline, clock: .continuous)
      if !Task.isCancelled { withAnimation(animation) { dismiss() } }
    }
  }

  private var animation: Animation? { reduceMotion ? nil : Feedback.shift }

  private var label: some View {
    HStack(spacing: 0) {
      if error { PixelIcon(.triangleAlert).foregroundStyle(Colors.danger).padding(.trailing, Tokens.fib13) }
      Text(message).textStyle(.uiSecondary).lineLimit(4)
        .padding(.vertical, Tokens.fib13)
      if let undo {
        Button {
          withAnimation(animation) { undo() }
        } label: {
          Text("Undo")
            .frame(minWidth: Tokens.rowIos, minHeight: Tokens.rowIos)
            .contentShape(Rectangle())
        }
        .tint(Colors.accent)
        .padding(.leading, Tokens.fib8)
      }
      Button {
        withAnimation(animation) { dismiss() }
      } label: {
        PixelIcon(.close, size: Tokens.iconSm)
          .frame(width: Tokens.rowIos, height: Tokens.rowIos)
          .contentShape(Rectangle())
      }
      .accessibilityLabel("Dismiss")
    }
    .padding(.leading, Tokens.fib13)
    .glassEffect(in: .capsule)
    .padding(.horizontal, Tokens.fib13)
  }

  private func distance(_ size: CGSize) -> CGFloat { max(abs(size.width), size.height) }

  private func swipe(from position: CGSize) -> some Gesture {
    DragGesture(minimumDistance: 4, coordinateSpace: .global)
      .onChanged { value in
        if origin == nil { origin = position }
        let next = translation(value.translation)
        if (distance(offset) > 50) != (distance(next) > 50) { Feedback.tick() }
        offset = next
      }
      .onEnded { value in
        origin = nil
        let travel = distance(offset)
        if travel > 50 {
          withAnimation(animation) { dismiss() }
        } else {
          let speed = offset.width == 0 ? value.velocity.height : value.velocity.width * (offset.width > 0 ? 1 : -1)
          let spring = Spring(duration: 0.22, bounce: 0.12)
          withAnimation(reduceMotion ? nil : .interpolatingSpring(spring, initialVelocity: -speed / max(1, travel))) {
            offset = .zero
          }
        }
      }
  }

  private func translation(_ delta: CGSize) -> CGSize {
    let x = delta.width + (origin?.width ?? 0)
    let y = max(0, delta.height + (origin?.height ?? 0))
    return abs(x) > y ? CGSize(width: x, height: 0) : CGSize(width: 0, height: y)
  }
}
