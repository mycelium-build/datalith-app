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
  let undo: (UndoOption) -> Void

  var body: some View {
    VStack(spacing: Tokens.fib5) {
      ForEach(notices) { item in
        FileMessage(message: item.text, dismiss: { dismiss(item.id) },
          undo: item.undo.map { option in { undo(option) } }, error: item.error)
          .task {
            guard item.undo == nil else { return }
            try? await Task.sleep(for: .seconds(5))
            if !Task.isCancelled { dismiss(item.id) }
          }
      }
    }
  }
}

struct FileNotice: Identifiable {
  let id = UUID()
  let text: String
  var undo: UndoOption?
  var error = false
}

struct FileMessage: View {
  let message: String
  let dismiss: () -> Void
  var undo: (() -> Void)?
  var error = false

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
    .onAppear { UIAccessibility.post(notification: .announcement, argument: message) }
  }
}
