import SwiftUI

struct FindInView: View {
  @Binding var query: String
  var count: String?
  var move: ((Int) -> Void)?
  var preview = false
  let close: () -> Void
  @FocusState private var focused: Bool

  var body: some View {
    HStack(spacing: 0) {
      PixelIcon(.search, size: Tokens.iconSm).foregroundStyle(Colors.textMuted)
        .padding(.horizontal, Tokens.fib8)
      TextField("Find", text: $query, prompt: Text("Find").foregroundStyle(Colors.textMuted))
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
    .onAppear { if !preview { focused = true } }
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
