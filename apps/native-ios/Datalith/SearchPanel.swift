import SwiftUI

struct SearchPanel: View {
  let view: SearchView
  let dispatch: (Action) -> Void
  /// False while a pan moves the content: a row lifted at its end is no tap.
  let allowsTap: () -> Bool
  @State private var query = ""
  @State private var selection: String?

  /// The rows a hardware keyboard moves through, in order.
  private var paths: [String] {
    switch view.body {
    case .recents(_, let rows): rows.map(\.path)
    case .results(let hits): hits.map(\.path)
    case .hint, .indexing, .searching: []
    }
  }

  /// The kind of body shown.
  private var kind: Int {
    switch view.body {
    case .hint: 0
    case .indexing: 1
    case .searching: 2
    case .recents: 3
    case .results: 4
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        HStack {
          Pixel(IconId.search.assetName).foregroundStyle(Theme.muted)
          SearchField(
            query: $query, placeholder: view.placeholder, label: view.label, move: move,
            close: { dispatch(.dismiss) },
            openSelection: {
              guard let selection, paths.contains(selection) else { return false }
              open(selection)
              return true
            }
          )
          .frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 10))
        }.padding(.horizontal, 12)
          .background(Theme.panel, in: RoundedRectangle(cornerRadius: 9))
        SurfaceHost(surface: view.bar, dispatch: dispatch)
      }.padding(.horizontal, 14).padding(.vertical, 8)
      Divider()
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            SearchBodyView(content: view.body, selection: selection, open: open)
          }
          // A lazy stack keeps rows of the kind it showed before: a new kind starts it afresh.
          .id(kind)
        }
        .onChange(of: selection) { _, path in
          if let path { proxy.scrollTo(path) }
        }
      }
    }
    .onAppear { query = view.query }
    .onChange(of: query) { _, text in
      selection = nil
      dispatch(.searchQueryChanged(query: text))
    }
  }

  private func open(_ path: String) {
    guard allowsTap() else { return }
    if case .recents = view.body {
      dispatch(.recentOpened(path: path))
    } else {
      dispatch(.searchHitOpened(path: path))
    }
  }

  private func move(_ step: Int) {
    let files = paths
    guard !files.isEmpty else { return }
    let previous = selection.flatMap { files.firstIndex(of: $0) } ?? (step > 0 ? -1 : files.count)
    selection = files[min(max(previous + step, 0), files.count - 1)]
  }
}

struct SearchField: UIViewRepresentable {
  @Binding var query: String
  let placeholder: String
  let label: String
  let move: (Int) -> Void
  let close: () -> Void
  let openSelection: () -> Bool

  final class Field: UITextField, UITextFieldDelegate, DocumentShortcutSource {
    var update: (String) -> Void = { _ in }
    var moveSelection: (Int) -> Void = { _ in }
    var closeSearch: () -> Void = {}
    var openSelection: () -> Bool = { false }
    override func didMoveToWindow() {
      super.didMoveToWindow()
      if window != nil { DispatchQueue.main.async { [weak self] in self?.becomeFirstResponder() } }
    }
    /// The search field's keys, from the core's table (`Search` scope).
    override var keyCommands: [UIKeyCommand]? {
      Keys.scope(.search).map { shortcut in
        let action: Selector =
          switch shortcut.id {
          case .searchUp: #selector(up)
          case .searchDown: #selector(down)
          case .searchClose: #selector(escape)
          case .searchOpen: #selector(enter)
          case .noteNew, .folderNew, .search, .editToggle, .navBack, .navForward, .settingsOpen,
            .dismiss, .baseViewPrevious, .baseViewNext, .todoSearch, .todoAdd, .editorBold,
            .editorItalic, .editorWikilink, .editorUndo, .editorRedo, .editorDone, .priorityUp,
            .priorityDown, .cellCommit, .cellCancel:
            #selector(escape)
          }
        let key = UIKeyCommand(input: shortcut.input, modifierFlags: shortcut.flags, action: action)
        key.discoverabilityTitle = shortcut.label
        key.wantsPriorityOverSystemBehavior = true
        return key
      }
    }
    @objc func up() { moveSelection(-1) }
    @objc func down() { moveSelection(1) }
    @objc func escape() { closeSearch() }
    @objc func enter() {
      if !openSelection() { resignFirstResponder() }
    }
    @objc func changed() { update(text ?? "") }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      resignFirstResponder()
      return false
    }
    override var intrinsicContentSize: CGSize {
      CGSize(width: UIView.noIntrinsicMetric, height: super.intrinsicContentSize.height)
    }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.adjustsFontForContentSizeCategory = true
    field.autocorrectionType = .no
    field.autocapitalizationType = .none
    field.returnKeyType = .search
    field.accessibilityIdentifier = "search.field"
    field.addTarget(field, action: #selector(Field.changed), for: .editingChanged)
    field.delegate = field
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    field.placeholder = placeholder
    field.accessibilityLabel = label
    if field.text != query { field.text = query }
    field.update = { query = $0 }
    field.moveSelection = move
    field.closeSearch = close
    field.openSelection = openSelection
  }
  static func dismantleUIView(_ field: Field, coordinator: ()) { field.resignFirstResponder() }
}
