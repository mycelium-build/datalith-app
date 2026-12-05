import SwiftUI

// The registry of SheetView (architecture §12.7): how each kind of sheet the core opens is drawn on
// iOS, as a sheet with detents. Text typed in a sheet stays in the native field and goes back in
// SheetSubmit; a new kind fails this build until it is drawn here.

/// The core's sheet, with the core's toasts under its content, as the sheet covers the screen:
/// a toast never covers a row of the sheet. A sheet of actions grows to hold its rows and the
/// toasts.
struct SheetHost: View {
  let sheet: SheetView
  let toasts: [Toast]
  let dispatch: (Action) -> Void
  /// The natural height of an actions sheet's rows, of the toasts, and the bottom safe area.
  @State private var rows: CGFloat = 0
  @State private var toastHeight: CGFloat = 0
  @State private var bottom: CGFloat = 0
  @State private var detent = PresentationDetent.medium
  /// The sheet's list holds all its rows: it does not scroll.
  @State private var fits = false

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
      // A grouped list, one section per group of the core's actions, as the system's own action
      // sheets; its height fits its rows.
      List {
        if let title {
          HStack(spacing: 12) {
            if let icon { Pixel(icon.assetName).foregroundStyle(Theme.ink) }
            Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
              .lineLimit(2).fixedSize(horizontal: false, vertical: true)
          }
          .listRowBackground(Color.clear)
          .accessibilityElement(children: .combine)
          .accessibilityAddTraits(.isHeader)
        }
        SurfaceSections(surface: actions, dispatch: dispatch)
      }
      .listStyle(.insetGrouped).listSectionSpacing(.compact)
      .contentMargins(.top, 16)
      .accessibilityIdentifier(actions.surface.key)
      // A list that fits does not scroll: a drag on it moves the sheet, and down dismisses it.
      .scrollDisabled(fits)
      .onScrollGeometryChange(for: [CGFloat].self) {
        [$0.contentSize.height + $0.contentInsets.top + $0.contentInsets.bottom, $0.containerSize.height]
      } action: { _, sizes in
        rows = sizes[0]
        fits = sizes[0] <= sizes[1] + 1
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
        List(folders, id: \.path) { folder in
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
            .padding(.leading, 16 * CGFloat(folder.depth))
            .contentShape(Rectangle())
          }
          .disabled(!folder.enabled)
          .listRowBackground(Theme.panel)
          .accessibilityIdentifier("sheet.move_to.row")
        }
        .listStyle(.insetGrouped)
      }
    case .todoFilter(let title, let actions), .todoSort(let title, let actions):
      List {
        Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
          .accessibilityAddTraits(.isHeader).listRowBackground(Color.clear)
        // The Sort sheet's direction is the system's segmented control.
        SurfaceSections(surface: actions, dispatch: dispatch, segmented: actions.surface == .todoSort)
      }
      .listStyle(.insetGrouped).listSectionSpacing(.compact).contentMargins(.top, 16)
      .accessibilityIdentifier(actions.surface.key)
      // A list that fits does not scroll: a drag on it moves the sheet, and down dismisses it.
      .scrollDisabled(fits)
      .onScrollGeometryChange(for: [CGFloat].self) {
        [$0.contentSize.height + $0.contentInsets.top + $0.contentInsets.bottom, $0.containerSize.height]
      } action: { _, sizes in
        rows = sizes[0]
        fits = sizes[0] <= sizes[1] + 1
      }
    case .todoTask(let task):
      TaskForm(task: task, dispatch: dispatch).id(task.id)
    case .graphFind(let title, let query, let rows, let empty):
      GraphFind(title: title, query: query, rows: rows, empty: empty, dispatch: dispatch)
    case .baseViews(let title, let views):
      List {
        Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
          .accessibilityAddTraits(.isHeader).listRowBackground(Color.clear)
        Section {
          ForEach(views, id: \.name) { view in
            Button {
              dispatch(.baseViewSelected(name: view.name))
            } label: {
              HStack(spacing: 12) {
                Pixel(view.icon.assetName)
                Text(view.name).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                if view.selected { Pixel(IconId.check.assetName).foregroundStyle(Theme.accent) }
              }
              .foregroundStyle(Theme.ink).contentShape(Rectangle())
            }
            .listRowBackground(Theme.panel)
            .accessibilityAddTraits(view.selected ? .isSelected : [])
            .accessibilityIdentifier("sheet.base_views.row")
          }
        }
      }
      .listStyle(.insetGrouped).contentMargins(.top, 16)
    case .kanbanMove(let title, let path, let moveTitle, let columns, let actions):
      List {
        Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
          .accessibilityAddTraits(.isHeader).listRowBackground(Color.clear)
        if !columns.isEmpty {
          themedSection(moveTitle) {
            ForEach(columns, id: \.key) { column in
              Button {
                dispatch(.kanbanCardMoved(row: path, column: column.key))
              } label: {
                HStack(spacing: 12) {
                  Pixel(IconId.arrowRight.assetName)
                  Text(column.label)
                  Spacer(minLength: 0)
                }
                .foregroundStyle(column.enabled ? Theme.ink : Theme.muted).contentShape(Rectangle())
              }
              .disabled(!column.enabled)
              .listRowBackground(Theme.panel)
              .accessibilityIdentifier("kanban.move." + column.label)
            }
          }
        }
        SurfaceSections(
          surface: actions, dispatch: dispatch,
          action: { .rowCommand(path: path, id: $0.command) })
      }
      .listStyle(.insetGrouped).listSectionSpacing(.compact).contentMargins(.top, 16)
      .accessibilityIdentifier(actions.surface.key)
      // A list that fits does not scroll: a drag on it moves the sheet, and down dismisses it.
      .scrollDisabled(fits)
      .onScrollGeometryChange(for: [CGFloat].self) {
        [$0.contentSize.height + $0.contentInsets.top + $0.contentInsets.bottom, $0.containerSize.height]
      } action: { _, sizes in
        rows = sizes[0]
        fits = sizes[0] <= sizes[1] + 1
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
        SurfaceSections(surface: actions, dispatch: dispatch)
      }
      .scrollContentBackground(.hidden)
      .contentMargins(.top, 24)
      .accessibilityIdentifier(actions.surface.key)
    }
  }

  /// The height of a sheet of rows (actions, a card's moves, the todo list's Filter and Sort): its
  /// rows and the toasts under them (the system caps it).
  private var fitted: PresentationDetent? {
    switch sheet {
    case .actions, .kanbanMove, .todoFilter, .todoSort: break
    case .name, .moveTo, .vaults, .todoTask, .baseViews, .graphFind: return nil
    }
    guard rows > 0 else { return nil }
    // The list's own insets hold the bottom safe area unless the toasts sit under it.
    return .height((rows + toastHeight + (toasts.isEmpty ? 0 : bottom)).rounded(.up))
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
    case .actions, .kanbanMove, .todoFilter, .todoSort:
      fitted.map { [$0, .large] } ?? [.medium, .large]
    case .name: [.medium]
    case .moveTo: [.large]
    case .vaults: [.medium, .large]
    case .todoTask: [.medium, .large]
    case .baseViews, .graphFind: [.medium, .large]
    }
  }
}

/// The graph's Find: a field the core filters by, then the nodes that match.
private struct GraphFind: View {
  let title: String
  let query: String
  let rows: [GraphFindRow]
  let empty: String?
  let dispatch: (Action) -> Void
  @State private var typed: String?
  @FocusState private var focused: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(title).themeFont(.headings, .headline, size: 20).foregroundStyle(Theme.ink)
        .accessibilityAddTraits(.isHeader).padding(.horizontal, 20).padding(.top, 28)
      TextField(title, text: Binding(get: { typed ?? query }, set: {
        typed = $0
        dispatch(.graphFindQueryChanged(query: $0))
      }))
      .textFieldStyle(.roundedBorder).autocorrectionDisabled()
      .textInputAutocapitalization(.never).focused($focused)
      .accessibilityIdentifier("graph.query").padding(20)
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          ForEach(rows, id: \.path) { row in
            Button {
              dispatch(.graphFindChosen(path: row.path))
            } label: {
              VStack(alignment: .leading, spacing: 2) {
                Text(row.label).foregroundStyle(Theme.ink)
                Text(row.path).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
              }
              .padding(.horizontal, 20).frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
              .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("graph.result." + row.path)
          }
          if let empty {
            Text(empty).foregroundStyle(Theme.muted).padding(20)
          }
        }
      }
    }
    .onAppear { focused = true }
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

/// A task's sheet: its description (as typed, kept by the core until the sheet closes), its
/// priority (⌥↑ ⌥↓ step it, as on the desktop), its creation date, then the core's actions.
private struct TaskForm: View {
  let task: TodoTaskView
  let dispatch: (Action) -> Void
  @State private var text = String()
  @FocusState private var focused: Bool
  private static let formatter: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.calendar = Calendar(identifier: .gregorian)
    f.dateFormat = "yyyy-MM-dd"
    return f
  }()

  private func edit(_ change: TodoEdit) { dispatch(.todoTaskEdited(edit: change)) }

  var body: some View {
    ThemedForm {
      themedSection(task.descriptionLabel) {
        TextField(task.descriptionLabel, text: $text, axis: .vertical)
          .focused($focused).accessibilityIdentifier("todo.description")
          .onChange(of: text) { if text != task.description { edit(.text(text: text)) } }
      }
      Section {
        TodoWrap {
          ForEach(task.priorities, id: \.label) { choice in
            let color = choice.tint.map(Self.color) ?? Theme.muted
            Button {
              edit(.priority(priority: choice.priority))
            } label: {
              Text(choice.label).foregroundStyle(color).padding(.horizontal, 8).padding(.vertical, 4)
                .background(
                  color.opacity(choice.selected ? 0.25 : 0.1), in: RoundedRectangle(cornerRadius: 4)
                )
                .overlay {
                  if choice.selected { RoundedRectangle(cornerRadius: 4).stroke(color, lineWidth: 2) }
                }
                .frame(minWidth: 44, minHeight: 44)
            }.buttonStyle(.plain).accessibilityAddTraits(choice.selected ? .isSelected : [])
              .accessibilityIdentifier("todo.priority." + (choice.priority ?? "none"))
          }
        }
      } header: {
        // The priority's title, with its steps (⌥↑ ⌥↓, the core's `TodoTask` scope, as on the
        // desktop) beside it, so the sheet keeps its height.
        HStack(spacing: 4) {
          Text(task.priorityLabel).themeFont(.headings, .footnote).foregroundStyle(Theme.muted)
          Spacer(minLength: 0)
          ForEach(Keys.scope(.todoTask), id: \.self) { shortcut in
            let up = shortcut.id == .priorityUp
            Button { edit(.priorityStep(up: up)) } label: {
              Pixel((up ? IconId.arrowUp : IconId.arrowDown).assetName).foregroundStyle(Theme.accent)
                .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
                // A 44-point target that does not make the title taller.
                .padding(.vertical, -15)
            }
            .buttonStyle(.borderless)
            .keyboardShortcut(shortcut.keyEquivalent, modifiers: shortcut.modifiers)
            .accessibilityLabel(up ? task.priorityUp : task.priorityDown)
            .accessibilityIdentifier(up ? "todo.priority.up" : "todo.priority.down")
          }
        }
      }
      themedSection(task.dateLabel) {
        if let date = task.date {
          DatePicker(
            task.dateLabel,
            selection: Binding(
              get: { Self.formatter.date(from: date) ?? Date() },
              set: { edit(.date(date: Self.formatter.string(from: $0))) }),
            displayedComponents: .date
          )
          .datePickerStyle(.compact).labelsHidden()
          Button(task.clearDate) { edit(.date(date: nil)) }
        } else {
          Button(task.setDate) { edit(.date(date: Self.formatter.string(from: Date()))) }
        }
      }
      // The task's actions together, under its date, as one group of rows.
      if !task.actions.items.isEmpty {
        Section {
          ForEach(task.actions.items, id: \.key) { item in ItemRow(item: item, dispatch: dispatch) }
        }
      }
    }
    .listSectionSpacing(.compact)
    .accessibilityIdentifier("todo.taskForm").scrollDismissesKeyboard(.immediately)
    .disabled(!task.editable).tint(Theme.accent)
    .onAppear {
      text = task.description
      focused = task.focus
    }
  }

  private static func color(_ rgb: UInt32) -> Color {
    Color(
      red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
      blue: Double(rgb & 255) / 255)
  }
}
