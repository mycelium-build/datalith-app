import SwiftUI

struct FindInView: View {
  @Binding var query: String
  var count: String?
  var move: ((Int) -> Void)?
  let close: () -> Void
  @FocusState private var focused: Bool

  var body: some View {
    HStack(spacing: 0) {
      PixelIcon(.search, size: Tokens.iconSm).foregroundStyle(Colors.textMuted)
        .padding(.horizontal, Tokens.fib8)
      TextField("Find", text: $query)
        .focused($focused)
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
        .submitLabel(.search)
        .onSubmit { move?(1) }
      if let move, let count {
        Text(count).textStyle(.caption).foregroundStyle(Colors.textMuted)
        key(.chevronUp, "Previous Match") { move(-1) }
        key(.chevronDown, "Next Match") { move(1) }
      }
      key(.close, "Close") { query = ""; close() }
    }
    .glassEffect()
    .onAppear { focused = true }
  }

  private func key(_ icon: Icon, _ name: LocalizedStringKey, perform: @escaping () -> Void) -> some View {
    Button(action: perform) {
      PixelIcon(icon, size: Tokens.iconSm)
        .frame(width: Tokens.rowIos, height: Tokens.rowIos)
        .contentShape(Rectangle())
    }
    .accessibilityLabel(name)
  }
}

struct DocumentScroll: ViewModifier {
  let phone: Bool
  let hideBars: (Bool) -> Void
  let find: () -> Void
  @State private var dragging = false
  @State private var scrolling = false
  @State private var pulled = false

  func body(content: Content) -> some View {
    content
      .scrollDismissesKeyboard(.interactively)
      .onScrollPhaseChange { _, phase in
        if dragging && phase != .interacting && pulled { find() }
        dragging = phase == .interacting
        scrolling = dragging || phase == .decelerating
        if !dragging { pulled = false }
      }
      .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.y + $0.contentInsets.top } action: { previous, offset in
        if dragging && offset < -Tokens.actionLg { pulled = true }
        if phone && scrolling {
          if offset < previous || offset <= 0 { hideBars(false) }
          else if offset > Tokens.barIos { hideBars(true) }
        }
      }
  }
}
