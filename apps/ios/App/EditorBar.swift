import SwiftUI

struct EditorBar: View {
  let controls: EditorControls
  let attach: (AttachmentKind) -> Void
  let find: () -> Void
  let done: () -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: Tokens.fib5) {
      if !controls.suggestions.isEmpty { suggestions }
      HStack(spacing: Tokens.fib8) {
        HStack(spacing: 0) {
          AttachmentMenu(choose: attach)
          style(.bold, "Bold", .bold)
          style(.italic, "Italic", .italic)
          style(.link, "Link", .wikiLink)
          key(.undo, "Undo") { controls.history(redo: false) }.disabled(!controls.undoable)
          key(.redo, "Redo") { controls.history(redo: true) }.disabled(!controls.redoable)
          key(.search, "Find and Replace", action: find)
          key(controls.pad ? .keyboard : .gamepad,
            controls.pad ? "Keyboard" : "Formatting Pad", action: controls.togglePad)
        }
        .padding(.horizontal, Tokens.fib5)
        .frame(maxWidth: 350)
        .glassEffect()
        Spacer(minLength: 0)
        Button(action: done) {
          PixelIcon(.check).frame(width: Tokens.iconMd, height: Tokens.iconMd)
        }
        .buttonStyle(.glassProminent)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .tint(Colors.accent)
        .accessibilityLabel("Done")
      }
    }
  }

  private func style(_ icon: Icon, _ name: LocalizedStringKey, _ action: NoteAction) -> some View {
    key(icon, name) { controls.format(action) }
      .tint(controls.actions.contains(action) ? Colors.accent : Colors.text)
  }

  private func key(_ icon: Icon, _ name: LocalizedStringKey, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      PixelIcon(icon)
        .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
        .contentShape(Rectangle())
    }
    .accessibilityLabel(name)
  }

  private var suggestions: some View {
    ScrollView(.horizontal) {
      HStack(spacing: Tokens.fib8) {
        ForEach(controls.suggestions, id: \.path) { item in
          Button { controls.accept(item) } label: {
            VStack(alignment: .leading) {
              Text(item.label).textStyle(.uiStrong)
              if let detail = item.detail { Text(detail).textStyle(.caption).foregroundStyle(Colors.textMuted) }
            }
          }
          .buttonStyle(.glass)
        }
      }
    }
    .scrollIndicators(.hidden)
  }
}
