import SwiftUI

extension EnvironmentValues {
  @Entry var closeAtEnd = false
}

extension View {
  func sheetClose(_ action: (() -> Void)? = nil) -> some View {
    modifier(SheetClose(action: action))
  }

  @ViewBuilder fileprivate func horizontalSheetBar() -> some View {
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

struct SheetBack: ViewModifier {
  var root = false
  @Environment(\.dismiss) private var dismiss

  func body(content: Content) -> some View {
    content
      .horizontalSheetBar()
      .navigationBarBackButtonHidden()
      .toolbar {
        if !root {
          ToolbarItem(placement: .topBarLeading) {
            Button { dismiss() } label: { PixelIcon(.chevronLeft).foregroundStyle(Colors.text) }
              .accessibilityLabel("Back")
          }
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
