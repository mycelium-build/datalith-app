import SwiftUI

extension Tokens {
  static let popover: CGFloat = 480
}

extension EnvironmentValues {
  @Entry var closeAtEnd = false
}

extension View {
  func sheetClose(_ action: (() -> Void)? = nil) -> some View {
    modifier(SheetClose(action: action))
  }

  @ViewBuilder func horizontalSheetBar() -> some View {
    if #available(iOS 27.1, *) { toolbarVerticalBehavior(.disabled) }
    else { self }
  }
}

private struct SheetClose: ViewModifier {
  let action: (() -> Void)?
  @Environment(\.dismiss) private var dismiss
  @Environment(\.closeAtEnd) private var closeAtEnd

  func body(content: Content) -> some View {
    content
      .horizontalSheetBar()
      .toolbar {
        ToolbarItem(placement: closeAtEnd ? .topBarPinnedTrailing : .cancellationAction) {
          Button {
            if let action { action() }
            else { dismiss() }
          } label: { PixelIcon(.close).foregroundStyle(Colors.text) }
          .accessibilityLabel("Close")
        }
      }
  }
}

struct SheetSave: View {
  var saving = false
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack {
        if saving { ProgressView() } else { PixelIcon(.check) }
        Text("Save").textStyle(.uiStrong)
      }
      .foregroundStyle(Colors.textOnAccent)
      .frame(maxWidth: .infinity, minHeight: Tokens.actionLg)
    }
    .buttonStyle(.glassProminent)
    .tint(Colors.accent)
    .padding(Tokens.marginIos)
  }
}

extension View {
  func folderActionBar(spacing: CGFloat? = nil, editing: Bool = false,
    @ViewBuilder action: @escaping (CGFloat) -> some View) -> some View {
    GeometryReader { proxy in
      let radius = proxy.concentricCornerRadii?.bottomLeading ?? 0
      let tablet = UIDevice.current.userInterfaceIdiom == .pad
      let margin = max(Tokens.fib8, radius - Tokens.rowIos / 2)
      safeAreaBar(edge: .bottom, spacing: spacing) {
        action(tablet ? Tokens.rowIos : Tokens.barIos)
          .padding(.horizontal, tablet ? margin : Tokens.marginIos)
          .padding(.bottom, editing ? Tokens.fib13 : tablet ? margin : 0)
      }
    }
  }
}
