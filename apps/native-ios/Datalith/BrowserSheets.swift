import SwiftUI

/// A recent vault: a tap opens it; its actions (Remove) are its swipe actions.
struct VaultRowView: View {
  let row: VaultRow
  let rowActions: SurfaceView
  let dispatch: (Action) -> Void

  var body: some View {
    Button {
      dispatch(.vaultSelected(grant: row.grant))
    } label: {
      HStack(spacing: 12) {
        Text(row.name).foregroundStyle(row.stale ? Theme.muted : Theme.ink)
          .fixedSize(horizontal: false, vertical: true)
        Spacer(minLength: 0)
        if row.current { Pixel(IconId.check.assetName).foregroundStyle(Theme.ink) }
      }
      .contentShape(Rectangle())
    }
    .listRowBackground(Theme.panel)
    .accessibilityLabel(row.name)
    .accessibilityAddTraits(row.current ? .isSelected : [])
    .accessibilityIdentifier("sheet.vaults.recent")
    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
      ForEach(rowActions.items, id: \.key) { item in
        Button {
          dispatch(.vaultRowCommand(grant: row.grant, id: item.command))
        } label: {
          Text(item.label)
        }
        .tint(item.destructive ? Theme.danger : Theme.accent)
        .disabled(!item.enabled)
        .accessibilityLabel(item.label)
        .accessibilityIdentifier(item.key)
      }
    }
  }
}

/// The name field: keyboard up, the core's selection (UTF-16 offsets), Return submits.
struct NameField: UIViewRepresentable {
  let title: String
  let text: String
  let start: Int
  let end: Int
  let dispatch: (Action) -> Void

  final class Field: UITextField, UITextFieldDelegate {
    var submit: (String) -> Void = { _ in }
    var selection = 0..<0
    private var opened = false

    override func didMoveToWindow() {
      super.didMoveToWindow()
      guard window != nil, !opened else { return }
      opened = true
      DispatchQueue.main.async {
        self.becomeFirstResponder()
        if let from = self.position(from: self.beginningOfDocument, offset: self.selection.lowerBound),
          let to = self.position(from: self.beginningOfDocument, offset: self.selection.upperBound)
        {
          self.selectedTextRange = self.textRange(from: from, to: to)
        }
      }
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      submit(text ?? "")
      return false
    }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.borderStyle = .roundedRect
    field.text = text
    field.selection = start..<max(start, end)
    field.adjustsFontForContentSizeCategory = true
    field.autocorrectionType = .no
    field.autocapitalizationType = .none
    field.returnKeyType = .done
    field.delegate = field
    field.accessibilityLabel = title
    field.accessibilityIdentifier = "sheet.name.field"
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    let dispatch = dispatch
    field.submit = { dispatch(.sheetSubmit(text: $0)) }
  }
}
