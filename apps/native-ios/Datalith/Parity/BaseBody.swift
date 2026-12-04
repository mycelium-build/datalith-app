import SwiftUI

// The registry of BaseBody (architecture §12.7): how each body of a Base view is drawn. The core
// holds the rows, cells, groups and summaries; a tap, a long press and a typed cell go back to it.
// A new body fails this build until it is drawn here.

/// A Base: the view shown with Views beside it, then the view.
struct BaseScreen: View {
  let view: DocumentView
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 4) {
        Text(base.view ?? String()).fontWeight(.semibold).foregroundStyle(Theme.accent)
          .accessibilityIdentifier("base.view")
        SurfaceHost(surface: base.header, dispatch: dispatch)
        Spacer(minLength: 0)
      }
      .frame(minHeight: 44).padding(.horizontal, 12)
      Theme.border.frame(height: 1)
      BaseBodyHost(base: base, frame: frame, dispatch: dispatch)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
    .buttonStyle(.plain)
  }
}

private struct BaseBodyHost: View {
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void

  var body: some View {
    switch base.body {
    case .loading(let text):
      message(text)
    case .error(let title, let message):
      VStack(spacing: 8) {
        Text(title).foregroundStyle(Theme.ink)
        Text(message).themeFont(.code, .footnote).foregroundStyle(Theme.danger)
      }.padding().frame(maxWidth: .infinity)
    case .empty(let text):
      message(text)
    case .table(let grid):
      BaseTable(grid: grid, base: base, dispatch: dispatch)
    case .list(let grid, let separator, let indent):
      BaseLines(grid: grid, separator: separator, indent: indent, base: base, dispatch: dispatch)
    case .cards(let grid):
      BaseCards(grid: grid, base: base, frame: frame, dispatch: dispatch)
    case .kanban(let grid):
      BaseBoard(grid: grid, base: base, frame: frame, dispatch: dispatch)
    case .graph(let session):
      frame.graph(session)
    }
  }

  private func message(_ text: String) -> some View {
    Text(text).foregroundStyle(Theme.muted).padding().frame(maxWidth: .infinity)
  }
}

/// A row's title: a tap opens its file as a followed link.
private struct RowTitle: View {
  let row: BaseRowView
  let dispatch: (Action) -> Void

  var body: some View {
    Button {
      dispatch(.baseRowOpened(path: row.path))
    } label: {
      Text(row.title).foregroundStyle(Color(uiColor: Theme.link)).multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(Rectangle())
    }
    .accessibilityIdentifier("base.title." + row.path)
  }
}

/// A row's long press and its accessibility action: the file's sheet, or a card's.
private struct RowActions: ViewModifier {
  let base: BaseView
  let path: String
  let dispatch: (Action) -> Void

  func body(content: Content) -> some View {
    content
      .simultaneousGesture(LongPressGesture().onEnded { _ in dispatch(.baseRowLongPressed(path: path)) })
      .accessibilityAction(named: base.labels.rowActions) { dispatch(.baseRowLongPressed(path: path)) }
  }
}

/// A cell: its text, a tap edits it in place when it is editable; the field when it is edited.
private struct BaseCell: View {
  let row: BaseRowView
  let column: String
  let index: Int
  let editor: BaseCellEditor?
  let dispatch: (Action) -> Void

  var body: some View {
    let cell = row.cells[index]
    if let editor, editor.row == row.path, editor.column == column {
      VStack(alignment: .leading, spacing: 2) {
        CellField(editor: editor, dispatch: dispatch)
          .frame(minWidth: 96, minHeight: max(44, ThemeFonts.ui(.interface).lineHeight + 10))
        if let error = editor.error {
          Text(error).themeFont(.interface, .caption1).foregroundStyle(Theme.danger)
        }
      }
    } else if cell.editable {
      Button {
        dispatch(.baseCellTapped(row: row.path, column: column))
      } label: {
        Text(verbatim: cell.text).fixedSize(horizontal: false, vertical: true)
          .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(Rectangle())
      }
      .accessibilityLabel(cell.label)
    } else {
      Text(verbatim: cell.text).fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .accessibilityLabel(cell.label)
    }
  }
}

/// The cell in editing: its field takes the keyboard; Return or a tap elsewhere commits the text,
/// Escape cancels.
private struct CellField: UIViewRepresentable {
  let editor: BaseCellEditor
  let dispatch: (Action) -> Void

  final class Field: UITextField, UITextFieldDelegate, UIGestureRecognizerDelegate {
    var submit: (String) -> Void = { _ in }
    var cancel: () -> Void = {}
    private lazy var outside = UITapGestureRecognizer(target: self, action: #selector(save))

    override func didMoveToWindow() {
      super.didMoveToWindow()
      outside.view?.removeGestureRecognizer(outside)
      guard let window else { return }
      outside.delegate = self
      outside.cancelsTouchesInView = false
      window.addGestureRecognizer(outside)
      becomeFirstResponder()
      selectedTextRange = textRange(from: beginningOfDocument, to: endOfDocument)
    }
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      guard let target = touch.view else { return false }
      return !target.isDescendant(of: self)
    }
    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool { true }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      save()
      return false
    }
    /// Escape, from the core's table (`Cell` scope); Return is the field's own.
    override var keyCommands: [UIKeyCommand]? {
      Keys.scope(.cell).filter { $0.id == .cellCancel }.map { shortcut in
        let escape = UIKeyCommand(input: shortcut.input, modifierFlags: shortcut.flags, action: #selector(discard))
        escape.wantsPriorityOverSystemBehavior = true
        return escape
      }
    }
    @objc func save() { submit(text ?? "") }
    @objc func discard() { cancel() }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.delegate = field
    field.text = editor.text
    field.adjustsFontForContentSizeCategory = true
    field.accessibilityLabel = editor.label
    field.accessibilityIdentifier = "base.cellEditor"
    if editor.numeric {
      field.keyboardType = UIDevice.current.userInterfaceIdiom == .pad ? .numbersAndPunctuation : .decimalPad
    }
    field.returnKeyType = .done
    field.autocapitalizationType = .none
    field.borderStyle = .roundedRect
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    field.submit = { dispatch(.baseCellCommitted(text: $0)) }
    field.cancel = { dispatch(.baseCellCancelled) }
  }
}

/// A group's heading, as a table, list and cards show it.
private func heading(_ title: String) -> some View {
  Text(title).themeFont(.headings, .subheadline).fontWeight(.semibold)
    .foregroundStyle(Theme.muted).padding(.horizontal, 8).padding(.vertical, 6)
    .accessibilityAddTraits(.isHeader)
}

/// Summary entries: the label, the summary's name and its value.
private func summaries(_ entries: [BaseSummaryView], title: String?) -> some View {
  VStack(alignment: .leading, spacing: 2) {
    if let title { Text(title).fontWeight(.semibold) }
    ForEach(entries, id: \.key) { entry in
      HStack(spacing: 6) {
        Text(entry.label)
        Text(entry.title)
        Text(entry.text).foregroundStyle(Theme.ink)
      }
    }
  }
  .themeFont(.interface, .subheadline).foregroundStyle(Theme.muted).padding(10)
  .frame(maxWidth: .infinity, alignment: .leading).background(Theme.mutedSurface)
}

/// A table: the title column pinned at the start, the others scrolling together sideways.
private struct BaseTable: View {
  let grid: BaseGrid
  let base: BaseView
  let dispatch: (Action) -> Void
  private let width: CGFloat = 148

  var body: some View {
    let title = grid.titleColumn.map(Int.init)
    ScrollView(.vertical) {
      HStack(alignment: .top, spacing: 0) {
        // The pinned title column.
        VStack(alignment: .leading, spacing: 0) {
          cell { Text(title.map { grid.columns[$0].label } ?? base.labels.name).fontWeight(.semibold).foregroundStyle(Theme.muted) }
          ForEach(Array(grid.groups.enumerated()), id: \.offset) { _, group in
            if let title = group.title { cell { heading(title) } }
            ForEach(group.rows, id: \.path) { row in
              cell { RowTitle(row: row, dispatch: dispatch) }
                .modifier(RowActions(base: base, path: row.path, dispatch: dispatch))
                .accessibilityIdentifier("base.row." + row.path)
            }
          }
        }
        .frame(width: 150).background(Theme.panel)
        ScrollView(.horizontal) {
          VStack(alignment: .leading, spacing: 0) {
            line { i in Text(grid.columns[i].label).fontWeight(.semibold).foregroundStyle(Theme.muted) }
            ForEach(Array(grid.groups.enumerated()), id: \.offset) { _, group in
              if group.title != nil { line { _ in Color.clear } }
              ForEach(group.rows, id: \.path) { row in
                line { i in
                  BaseCell(row: row, column: grid.columns[i].key, index: i, editor: base.cell, dispatch: dispatch)
                }
              }
            }
          }
        }
      }
      if !grid.footer.isEmpty { summaries(grid.footer, title: base.labels.summary) }
    }
  }

  private func cell<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
    content().padding(.horizontal, 8).frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
      .overlay(alignment: .bottom) { Theme.border.frame(height: 1) }
  }

  private func line<Content: View>(@ViewBuilder _ content: @escaping (Int) -> Content) -> some View {
    let title = grid.titleColumn.map(Int.init)
    return HStack(spacing: 0) {
      ForEach(grid.columns.indices.filter { $0 != title }, id: \.self) { i in
        content(i).padding(.horizontal, 8).frame(width: width, alignment: .leading)
      }
    }
    .frame(minHeight: 48)
    .overlay(alignment: .bottom) { Theme.border.frame(height: 1) }
  }
}

/// A list: each row's marker and title, then its other columns, labelled.
private struct BaseLines: View {
  let grid: BaseGrid
  let separator: String
  let indent: Bool
  let base: BaseView
  let dispatch: (Action) -> Void

  var body: some View {
    let title = grid.titleColumn.map(Int.init)
    let others = grid.columns.indices.filter { $0 != title }
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if !grid.footer.isEmpty { summaries(grid.footer, title: base.labels.summary) }
        ForEach(Array(grid.groups.enumerated()), id: \.offset) { _, group in
          if let title = group.title { heading(title) }
          if !group.summaries.isEmpty { summaries(group.summaries, title: base.labels.summary) }
          ForEach(group.rows, id: \.path) { row in
            VStack(alignment: .leading, spacing: 0) {
              HStack(alignment: .firstTextBaseline, spacing: 6) {
                if let marker = row.marker { Text(marker).foregroundStyle(Theme.muted) }
                RowTitle(row: row, dispatch: dispatch)
              }
              .modifier(RowActions(base: base, path: row.path, dispatch: dispatch))
              .accessibilityIdentifier("base.row." + row.path)
              TodoWrap(spacing: 4) {
                ForEach(Array(others.enumerated()), id: \.element) { n, i in
                  HStack(spacing: 4) {
                    if n > 0 { Text(separator).foregroundStyle(Theme.muted) }
                    Text(grid.columns[i].label).foregroundStyle(Theme.muted)
                    BaseCell(row: row, column: grid.columns[i].key, index: i, editor: base.cell, dispatch: dispatch)
                      .fixedSize(horizontal: true, vertical: false)
                  }
                }
              }
              .themeFont(.interface, .subheadline).padding(.leading, indent ? 18 : 0)
            }
            .padding(.horizontal, 12).padding(.vertical, 4)
            Theme.border.frame(height: 1)
          }
        }
      }
    }
  }
}

/// A card's cover: a vault image or a web address.
private struct Cover: View {
  let path: String
  let frame: DocumentFrame
  @State private var bitmap: UIImage?

  var body: some View {
    Color.clear.aspectRatio(1.5, contentMode: .fit).overlay {
      if let url = URL(string: path), ["https", "http"].contains(url.scheme?.lowercased() ?? "") {
        AsyncImage(url: url) { image in
          image.resizable().scaledToFill()
        } placeholder: {
          Theme.mutedSurface
        }
      } else if let bitmap {
        Image(uiImage: bitmap).resizable().scaledToFill()
      } else {
        Theme.mutedSurface
      }
    }
    .clipped().accessibilityHidden(true)
    .task(id: path) {
      if !path.hasPrefix("https://"), !path.hasPrefix("http://") { bitmap = await frame.cover(path) }
    }
  }
}

/// A card, of Cards and of a board alike (decision 11): its cover, its title and one muted line.
private struct Card: View {
  let row: BaseRowView
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  let key: String

  var body: some View {
    Button {
      dispatch(.baseRowOpened(path: row.path))
    } label: {
      VStack(alignment: .leading, spacing: 0) {
        if let cover = row.cover { Cover(path: cover, frame: frame) }
        VStack(alignment: .leading, spacing: 3) {
          Text(row.title).fontWeight(.semibold).foregroundStyle(Theme.ink)
          if let line = row.line { Text(line).foregroundStyle(Theme.muted).lineLimit(1) }
        }
        .padding(8).frame(maxWidth: .infinity, alignment: .leading)
      }
      .background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
      .clipShape(RoundedRectangle(cornerRadius: 6)).contentShape(Rectangle())
    }
    .simultaneousGesture(LongPressGesture().onEnded { _ in dispatch(.baseRowLongPressed(path: row.path)) })
    .accessibilityLabel([row.title, row.line].compactMap { $0 }.joined(separator: ", "))
    .accessibilityAction(named: base.labels.rowActions) { dispatch(.baseRowLongPressed(path: row.path)) }
    .accessibilityIdentifier(key + row.path)
  }
}

/// Cards, as many to a line as fit.
private struct BaseCards: View {
  let grid: BaseGrid
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @Environment(\.dynamicTypeSize) private var size

  var body: some View {
    GeometryReader { geo in
      let count = size.isAccessibilitySize ? 1 : max(1, min(4, Int((geo.size.width - 16) / 166)))
      ScrollView {
        if !grid.footer.isEmpty { summaries(grid.footer, title: base.labels.summary) }
        ForEach(Array(grid.groups.enumerated()), id: \.offset) { _, group in
          if let title = group.title { heading(title).frame(maxWidth: .infinity, alignment: .leading) }
          LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(), spacing: 16, alignment: .top), count: count),
            spacing: 16
          ) {
            ForEach(group.rows, id: \.path) { row in
              Card(row: row, base: base, frame: frame, dispatch: dispatch, key: "base.card.")
            }
          }
          .padding(16)
        }
      }
    }
  }
}

/// A board: its columns as pages with their tabs, cards as in Cards. A tap opens a card; a long
/// press gives its sheet (Move to…, its file's actions). The column shown is the core's New card
/// column.
private struct BaseBoard: View {
  let grid: BaseGrid
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @State private var page: String?
  @Environment(\.horizontalSizeClass) private var sizeClass

  private var current: String? { page ?? grid.column ?? grid.groups.first?.key }
  /// The column the core shows: a card moved there, the one shown last.

  var body: some View {
    let wide = sizeClass == .regular
    VStack(spacing: 0) {
      ScrollView(.horizontal) {
        HStack(spacing: 4) {
          ForEach(grid.groups, id: \.key) { group in
            let active = group.key == current
            Button {
              page = group.key
            } label: {
              Text(group.title ?? group.heading ?? String()).themeFont(.headings, .subheadline).fontWeight(.semibold)
                .foregroundStyle(active ? Theme.ink : Theme.muted)
                .padding(.horizontal, 8).frame(minHeight: 44)
                .overlay(alignment: .bottom) { if active { Theme.accent.frame(height: 2) } }
                .contentShape(Rectangle())
            }
            .accessibilityIdentifier("kanban.tab." + (group.heading ?? ""))
            .accessibilityAddTraits(active ? .isSelected : [])
          }
        }.padding(.horizontal, 8)
      }.scrollIndicators(.hidden)
      ScrollView(.horizontal) {
        LazyHStack(alignment: .top, spacing: wide ? 12 : 0) {
          ForEach(grid.groups, id: \.key) { group in
            ScrollView {
              LazyVStack(spacing: 8) {
                ForEach(group.rows, id: \.path) { row in
                  Card(row: row, base: base, frame: frame, dispatch: dispatch, key: "kanban.card.")
                }
              }.padding(8)
            }
            .containerRelativeFrame(.horizontal) { length, _ in wide ? min(300, length) : length }
            .background(Theme.panel.opacity(0.5), in: RoundedRectangle(cornerRadius: 6))
            .id(group.key)
          }
        }
        .scrollTargetLayout()
      }
      .scrollTargetBehavior(.viewAligned(limitBehavior: .alwaysByOne))
      .scrollPosition(id: $page)
      .scrollIndicators(.hidden)
    }
    .onChange(of: current, initial: true) { _, key in
      if let key { dispatch(.kanbanColumnShown(column: key)) }
    }
    .onChange(of: grid.column) { _, column in
      if let column, column != page { withAnimation { page = column } }
    }
  }
}
