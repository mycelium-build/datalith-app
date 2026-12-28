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
  var onDrag: (() -> Void)? = nil
  let find: () -> Void
  @State private var dragging = false
  @State private var pulled = false
  @State private var decided = false

  func body(content: Content) -> some View {
    content
      .scrollDismissesKeyboard(.interactively)
      .onScrollPhaseChange { _, phase in update(phase) }
      .onScrollGeometryChange(for: ScrollGeometry.self) { $0 } action: { previous, current in
        guard dragging else { return }
        let offset = current.contentOffset.y + current.contentInsets.top
        if offset < -Tokens.actionLg { pulled = true }
        // Changing the bars also moves the content. Decide only once per drag.
        guard phone, !decided, current.contentInsets == previous.contentInsets,
          current.containerSize == previous.containerSize else { return }
        let delta = current.contentOffset.y - previous.contentOffset.y
        if delta < 0 {
          decided = true
          hideBars(false)
        } else if delta > 0, offset > Tokens.barIos, current.contentSize.height > current.containerSize.height {
          decided = true
          hideBars(true)
        }
      }
  }

  private func update(_ phase: ScrollPhase) {
    if dragging && phase != .interacting && pulled { find() }
    dragging = phase == .interacting
    if dragging { onDrag?() }
    else { pulled = false; decided = false }
  }
}
