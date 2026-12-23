import SwiftUI

struct TaskEditor: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  let line: UInt64
  @State var value: String
  var body: some View {
    NavigationStack {
      TextField(text(key: .description), text: $value, axis: .vertical)
        .padding(Tokens.space4).frame(maxHeight: .infinity, alignment: .top)
        .navigationTitle(text(key: .editTask)).navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) {
            Button {
              dismiss()
            } label: {
              Pixel("close")
            }.accessibilityLabel(text(key: .close))
          }
          ToolbarItem(placement: .confirmationAction) {
            Button(text(key: .save)) {
              if vault.save(editTask(source: vault.source, line: line, input: value)) { dismiss() }
            }.disabled(
              value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || value.contains("\n"))
          }
        }
    }.presentationDetents([.medium, .large])
  }
}

struct SquareToggle: ToggleStyle {
  @Environment(\.colors) var colors
  func makeBody(configuration: Configuration) -> some View {
    Button {
      configuration.isOn.toggle()
    } label: {
      ZStack {
        Rectangle().strokeBorder(Color(rgba: colors.textMuted), lineWidth: Tokens.borderWidth)
        if configuration.isOn {
          Rectangle().fill(Color(rgba: colors.accent))
          Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.textOnAccent))
        }
      }.frame(width: Tokens.iconMd + Tokens.borderWidth, height: Tokens.iconMd + Tokens.borderWidth)
        .frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(configuration.isOn ? .isSelected : [])
  }
}
