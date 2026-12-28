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

  var body: some View {
    HStack(spacing: Tokens.fib13) {
      if error { PixelIcon(.triangleAlert).foregroundStyle(Colors.danger) }
      Text(message).textStyle(.uiSecondary).lineLimit(4)
      if let undo { Button("Undo", action: undo).tint(Colors.accent) }
      Button(action: dismiss) { PixelIcon(.close, size: Tokens.iconSm) }.accessibilityLabel("Dismiss")
    }
    .padding(Tokens.fib13)
    .glassEffect(in: .capsule)
    .padding(.horizontal, Tokens.fib13)
    .offset(x: offset.width, y: offset.height + (visible ? 0 : 14))
    .opacity(visible ? 1 - min(0.8, max(abs(offset.width), offset.height) / 160) : 0)
    .highPriorityGesture(DragGesture(minimumDistance: 6, coordinateSpace: .global)
      .onChanged { offset = translation($0.translation) }
      .onEnded { value in
        let travel = translation(value.translation)
        if max(abs(travel.width), travel.height) > 50 { dismiss() }
        else { withAnimation(animation) { offset = .zero } }
      })
    .task(id: message) {
      withAnimation(animation) { visible = true }
      if error { Feedback.reject() }
      UIAccessibility.post(notification: .announcement, argument: message)
      let deadline = (created ?? .now) + .seconds(undo == nil && !error ? 5 : 8)
      try? await Task.sleep(until: deadline, clock: .continuous)
      if !Task.isCancelled { dismiss() }
    }
  }

  private var animation: Animation? { reduceMotion ? nil : .easeOut(duration: 0.2) }

  private func translation(_ delta: CGSize) -> CGSize {
    let y = max(0, delta.height)
    return abs(delta.width) > y ? CGSize(width: delta.width, height: 0) : CGSize(width: 0, height: y)
  }
}
