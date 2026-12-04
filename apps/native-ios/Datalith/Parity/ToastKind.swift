import SwiftUI

// The registry of ToastKind (architecture §12.7): the tint of each tone, and the toast stack. The
// core times, stacks and announces every toast; this file draws them and reports a swipe, the
// action, and a finger or VoiceOver's focus on it (which holds a toast's clock).

extension ToastKind {
  @MainActor var tint: Color {
    switch self {
    case .info: Color(uiColor: Theme.info)
    case .success: Color(uiColor: Theme.success)
    case .warning: Color(uiColor: Theme.warning)
    case .error: Theme.danger
    }
  }
}

/// The core's toasts, oldest first, the newest nearest the bottom.
struct ToastHost: View {
  let toasts: [Toast]
  let dispatch: (Action) -> Void

  var body: some View {
    VStack(spacing: 4) {
      ForEach(Array(toasts.enumerated()), id: \.element.id) { index, toast in
        ToastCard(toast: toast, dispatch: dispatch)
          .scaleEffect(1 - 0.025 * CGFloat(toasts.count - 1 - index))
          .transition(.move(edge: .bottom).combined(with: .opacity))
      }
    }
    .frame(maxWidth: 480)
    .padding(.horizontal, 16)
    .animation(.easeOut(duration: 0.2), value: toasts.map(\.id))
  }
}

private struct ToastCard: View {
  let toast: Toast
  let dispatch: (Action) -> Void
  private enum Part { case text, action }
  @AccessibilityFocusState private var focus: Part?
  /// A finger is on the toast (reading it, about to press Undo): its clock waits too.
  @GestureState private var touching = false

  var body: some View {
    HStack(spacing: 8) {
      Pixel(toast.icon.assetName).foregroundStyle(toast.kind.tint)
      Text(toast.text).foregroundStyle(Theme.ink).fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityFocused($focus, equals: .text)
      if let action = toast.action {
        Button {
          dispatch(.toastAction(id: toast.id))
        } label: {
          Text(action).foregroundStyle(Theme.accent).frame(minHeight: 44)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("toast.action")
        .accessibilityFocused($focus, equals: .action)
      }
    }
    .themeFont()
    .padding(.horizontal, 14).padding(.vertical, 4)
    .background(Theme.panel, in: RoundedRectangle(cornerRadius: 10))
    .overlay(RoundedRectangle(cornerRadius: 10).stroke(Theme.border))
    .shadow(radius: 3)
    // A swipe down puts it away.
    .gesture(
      DragGesture(minimumDistance: 12).onEnded { drag in
        if drag.translation.height > 24 { dispatch(.toastDismissed(id: toast.id)) }
      }
    )
    .accessibilityElement(children: .contain)
    .accessibilityIdentifier("toast")
    // Seen from touch down, alongside the swipe and the action button, and reset when the touch
    // ends or is cancelled.
    .simultaneousGesture(
      DragGesture(minimumDistance: 0).updating($touching) { _, touching, _ in touching = true }
    )
    // The core holds the clock while a finger or VoiceOver is on the toast.
    .onChange(of: focus != nil || touching) { _, held in dispatch(.toastHeld(id: toast.id, held: held)) }
  }
}
