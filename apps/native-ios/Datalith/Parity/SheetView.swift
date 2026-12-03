import SwiftUI

// The registry of SheetView (architecture §12.7): how each kind of sheet the core opens is drawn on
// iOS, as a sheet with detents. Text typed in a sheet stays in the native field and goes back in
// SheetSubmit; a new kind fails this build until it is drawn here.

/// The core's sheet, with the core's toasts under its content, as the sheet covers the screen:
/// a toast never covers a row of the sheet. A sheet of actions grows to hold its rows and the
/// toasts, as on Android.
struct SheetHost: View {
  let sheet: SheetView
  let toasts: [Toast]
  let dispatch: (Action) -> Void
  /// The natural height of an actions sheet's rows, of the toasts, and the bottom safe area.
  @State private var rows: CGFloat = 0
  @State private var toastHeight: CGFloat = 0
  @State private var bottom: CGFloat = 0
  @State private var detent = PresentationDetent.medium

  var body: some View {
    VStack(spacing: 0) {
      content.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
      ToastHost(toasts: toasts, dispatch: dispatch).padding(.bottom, toasts.isEmpty ? 0 : 8)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { toastHeight = $0 }
    }
    .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.bottom } action: { bottom = $0 }
    .presentationDetents(detents, selection: selection)
    .presentationDragIndicator(.visible)
    .themedSheet()
  }

  @ViewBuilder private var content: some View {
    switch sheet {
    case .actions(let title, let icon, let actions):
      ScrollView {
        VStack(alignment: .leading, spacing: 8) {
          if let title {
            HStack(spacing: 12) {
              if let icon { Pixel(icon.assetName).foregroundStyle(Theme.ink) }
              Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
                .lineLimit(2).fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 20)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
          }
          SurfaceHost(surface: actions, dispatch: dispatch)
        }
        .padding(.top, 28).padding(.bottom, 12)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { rows = $0 }
      }
    case .name(let title, let text, let start, let end, let error):
      VStack(alignment: .leading, spacing: 12) {
        Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
          .accessibilityAddTraits(.isHeader)
        NameField(title: title, text: text, start: Int(start), end: Int(end), dispatch: dispatch)
          // A new sheet starts afresh; the core's error keeps what was typed.
          .id(title + "\u{0}" + text)
          .frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 20))
        if let error {
          Text(error).foregroundStyle(Theme.danger).fixedSize(horizontal: false, vertical: true)
        }
      }
      .padding(24).padding(.top, 12)
    case .moveTo(let title, let path, let folders):
      VStack(alignment: .leading, spacing: 0) {
        Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
          .accessibilityAddTraits(.isHeader).padding(20).padding(.top, 12)
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(folders, id: \.path) { folder in
              Button {
                dispatch(.rowDropped(path: path, folder: folder.path))
              } label: {
                HStack(spacing: 12) {
                  Pixel(IconId.folder.assetName)
                  Text(folder.name).multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                  Spacer(minLength: 0)
                }
                .foregroundStyle(folder.enabled ? Theme.ink : Theme.muted)
                .padding(.leading, 20 + 16 * CGFloat(folder.depth)).padding(.trailing, 20)
                .frame(minHeight: 48).contentShape(Rectangle())
              }
              .buttonStyle(.plain)
              .disabled(!folder.enabled)
              .accessibilityIdentifier("sheet.move_to.row")
            }
          }
        }
      }
    case .vaults(let rows, let rowActions, let actions):
      List {
        if !rows.isEmpty {
          Section {
            ForEach(rows, id: \.grant) { row in
              VaultRowView(row: row, rowActions: rowActions, dispatch: dispatch)
            }
          }
        }
        Section {
          SurfaceHost(surface: actions, dispatch: dispatch)
            .listRowInsets(EdgeInsets())
        }
      }
      .scrollContentBackground(.hidden)
      .contentMargins(.top, 24)
    }
  }

  /// An actions sheet's height: its rows and the toasts under them (the system caps it).
  private var fitted: PresentationDetent? {
    guard case .actions = sheet, rows > 0 else { return nil }
    return .height((rows + toastHeight + bottom).rounded(.up))
  }

  /// The detent the user dragged to while this sheet offers it, else the fitted height (or the
  /// first): a new toast or row count resizes the sheet unless it was pulled up.
  private var selection: Binding<PresentationDetent> {
    Binding(
      get: {
        let offered = detents
        if offered.contains(detent) && (detent == .large || fitted == nil) { return detent }
        return fitted ?? (offered.contains(.medium) ? .medium : .large)
      },
      set: { detent = $0 })
  }

  private var detents: Set<PresentationDetent> {
    switch sheet {
    case .actions: fitted.map { [$0, .large] } ?? [.medium, .large]
    case .name: [.medium]
    case .moveTo: [.large]
    case .vaults: [.medium, .large]
    }
  }
}

/// A recent vault: a tap opens it; its actions (Remove) are its swipe actions.
private struct VaultRowView: View {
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
      .frame(minHeight: 44).contentShape(Rectangle())
    }
    .buttonStyle(.plain)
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
private struct NameField: UIViewRepresentable {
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
