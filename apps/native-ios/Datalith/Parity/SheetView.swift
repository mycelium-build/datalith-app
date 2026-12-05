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
