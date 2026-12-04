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
    private var shown: NSObjectProtocol?

    /// Once the keyboard is up, the table scrolls the field above it: the app draws under the
    /// keyboard, so nothing else moves it.
    private func avoidKeyboard() {
      if let shown { NotificationCenter.default.removeObserver(shown) }
      shown = NotificationCenter.default.addObserver(
        forName: UIResponder.keyboardDidChangeFrameNotification, object: nil, queue: .main
      ) { [weak self] note in
        guard let self, self.isFirstResponder, let window = self.window,
          let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        let top = window.convert(end, from: nil).minY - 8
        let field = self.convert(self.bounds, to: window)
        guard field.maxY > top else { return }
        // The nearest scroll view that scrolls up and down: the table's, not its sideways one.
        var view = self.superview
        while let current = view {
          if let scroll = current as? UIScrollView, scroll.contentSize.height > scroll.bounds.height + 1 {
            scroll.setContentOffset(
              CGPoint(x: scroll.contentOffset.x, y: scroll.contentOffset.y + field.maxY - top), animated: true)
            return
          }
          view = current.superview
        }
      }
    }
    deinit { if let shown { NotificationCenter.default.removeObserver(shown) } }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      outside.view?.removeGestureRecognizer(outside)
      guard let window else { return }
      outside.delegate = self
      outside.cancelsTouchesInView = false
      window.addGestureRecognizer(outside)
      avoidKeyboard()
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
  Summaries(entries: entries, title: title)
}

/// Summary entries, one per line; at an accessibility text size, all on one line that scrolls
/// sideways, so the rows under them stay on the first screen.
private struct Summaries: View {
  let entries: [BaseSummaryView]
  let title: String?
  @Environment(\.dynamicTypeSize) private var size

  var body: some View {
    Group {
      if size.isAccessibilitySize {
        ScrollView(.horizontal, showsIndicators: false) {
          HStack(spacing: 20) {
            if let title { Text(title).fontWeight(.semibold).fixedSize() }
            ForEach(entries, id: \.key) { entry($0).fixedSize() }
          }
          .padding(10)
        }
        .accessibilityIdentifier("base.summary")
      } else {
        VStack(alignment: .leading, spacing: 2) {
          if let title { Text(title).fontWeight(.semibold) }
          ForEach(entries, id: \.key) { entry($0) }
        }
        .padding(10)
      }
    }
    .themeFont(.interface, .subheadline).foregroundStyle(Theme.muted)
    .frame(maxWidth: .infinity, alignment: .leading).background(Theme.mutedSurface)
  }

  private func entry(_ entry: BaseSummaryView) -> some View {
    HStack(spacing: 6) {
      Text(entry.label)
      Text(entry.title)
      Text(entry.text).foregroundStyle(Theme.ink)
    }
    .accessibilityElement(children: .combine)
  }
}

/// A table: the title column pinned at the start, the others scrolling together sideways. Each
/// row is one line, its title and its cells side by side, so they keep one height; a group's
/// heading and summaries stay over its rows. A column grows to its label's longest word, so a
/// label breaks only between words; one too long for the screen ends in an ellipsis.
private struct BaseTable: View {
  let grid: BaseGrid
  let base: BaseView
  let dispatch: (Action) -> Void
  @State private var sideways: CGFloat = 0
  /// Each label's longest word, measured in the label's font, by column (-1: the title column).
  @State private var words: [Int: CGFloat] = [:]
  /// How far the keyboard covers the table.
  @State private var keyboard: CGFloat = 0
  private let width: CGFloat = 148
  private let pinned: CGFloat = 150
  /// A label's padding, and a point for rounding.
  private let inset: CGFloat = 18

  var body: some View {
    let title = grid.titleColumn.map(Int.init)
    let others = grid.columns.indices.filter { $0 != title }
    GeometryReader { geo in
      let pinned = pinnedWidth(geo.size.width)
      let cap = max(width, geo.size.width - pinned)
      ScrollViewReader { proxy in
        ScrollView(.vertical) {
          ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
              line {
                titleCell(pinned) {
                  label(title.map { grid.columns[$0].label } ?? base.labels.name, column: -1, cap: pinned)
                }
                ForEach(others, id: \.self) { i in
                  valueCell(columnWidth(i, cap: cap)) { label(grid.columns[i].label, column: i, cap: cap) }
                }
              }
              .accessibilityIdentifier("base.columns")
              ForEach(Array(grid.groups.enumerated()), id: \.offset) { _, group in
                if let title = group.title {
                  heading(title).frame(width: geo.size.width, alignment: .leading).offset(x: sideways)
                    .overlay(alignment: .bottom) { Theme.border.frame(height: 1) }
                }
                if !group.summaries.isEmpty {
                  summaries(group.summaries, title: nil).frame(width: geo.size.width).offset(x: sideways)
                }
                ForEach(group.rows, id: \.path) { row in
                  line {
                    titleCell(pinned) { RowTitle(row: row, dispatch: dispatch) }
                      .modifier(RowActions(base: base, path: row.path, dispatch: dispatch))
                      .accessibilityIdentifier("base.row." + row.path)
                    ForEach(others, id: \.self) { i in
                      valueCell(columnWidth(i, cap: cap)) {
                        BaseCell(row: row, column: grid.columns[i].key, index: i, editor: base.cell, dispatch: dispatch)
                      }
                      .id(cellId(row.path, grid.columns[i].key))
                    }
                  }
                }
              }
            }
          }
          .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.x + $0.contentInsets.leading } action: {
            _, x in sideways = max(0, x)
          }
          if !grid.footer.isEmpty { summaries(grid.footer, title: base.labels.summary) }
        }
        // The app draws under the keyboard (the shell ignores the safe area): the table keeps its
        // rows over the keyboard itself; the edited field scrolls itself above it (CellField).
        .safeAreaPadding(.bottom, keyboard)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) {
          let end = ($0.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect) ?? .null
          keyboard = end.isNull ? 0 : max(0, geo.frame(in: .global).maxY - end.minY)
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
          keyboard = 0
        }
        .onChange(of: base.cell.map { cellId($0.row, $0.column) }) { reveal(proxy) }
      }
    }
  }

  private func cellId(_ row: String, _ column: String) -> String { "cell:" + row + "\u{1}" + column }

  private func reveal(_ proxy: ScrollViewProxy) {
    guard let cell = base.cell else { return }
    withAnimation { proxy.scrollTo(cellId(cell.row, cell.column)) }
  }

  private func pinnedWidth(_ screen: CGFloat) -> CGFloat {
    min(max(pinned, (words[-1] ?? 0) + inset), screen / 2)
  }

  private func columnWidth(_ column: Int, cap: CGFloat) -> CGFloat {
    min(max(width, (words[column] ?? 0) + inset), cap)
  }

  /// A column's label: it wraps between words; a word wider than the screen allows ends it in an
  /// ellipsis, and VoiceOver reads the whole label.
  private func label(_ text: String, column: Int, cap: CGFloat) -> some View {
    let parts: [Substring] = text.split(separator: " ")
    let word = parts.max(by: { $0.count < $1.count }).map { String($0) } ?? text
    let fits = (words[column] ?? 0) + inset <= cap
    return Text(text).fontWeight(.semibold).foregroundStyle(Theme.muted)
      .lineLimit(fits ? nil : 1).truncationMode(.tail)
      .accessibilityLabel(text)
      .background(alignment: .leading) {
        Text(word).fontWeight(.semibold).fixedSize().hidden()
          .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { words[column] = $0 }
      }
  }

  /// One line of the table: its cells share the tallest one's height.
  private func line<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
    HStack(alignment: .center, spacing: 0) { content() }
      .fixedSize(horizontal: false, vertical: true)
      .overlay(alignment: .bottom) { Theme.border.frame(height: 1) }
  }

  /// The title column's cell: it stays at the start while the other cells scroll under it.
  private func titleCell<Content: View>(_ width: CGFloat, @ViewBuilder _ content: () -> Content) -> some View {
    content().padding(.horizontal, 8)
      .frame(width: width, alignment: .leading).frame(minHeight: 48, maxHeight: .infinity)
      .background(Theme.panel).offset(x: sideways).zIndex(1)
  }

  private func valueCell<Content: View>(_ width: CGFloat, @ViewBuilder _ content: () -> Content) -> some View {
    content().padding(.horizontal, 8)
      .frame(width: width, alignment: .leading).frame(minHeight: 48, maxHeight: .infinity)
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
  /// The card's own long press; a board's comes from the board, which also drags.
  var hold = true
  /// Whether a tap opens the card now: not when it ends a board's drag.
  var opens: () -> Bool = { true }
  @Environment(\.dynamicTypeSize) private var size

  var body: some View {
    Button {
      if opens() { dispatch(.baseRowOpened(path: row.path)) }
    } label: {
      // At the accessibility text sizes the cover is a thumbnail beside the title, so a screen
      // still shows several cards.
      let layout = size.isAccessibilitySize
        ? AnyLayout(HStackLayout(alignment: .top, spacing: 0)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
      layout {
        if let cover = row.cover {
          Cover(path: cover, frame: frame)
            .frame(width: size.isAccessibilitySize ? 64 : nil)
            .padding(size.isAccessibilitySize ? 8 : 0)
        }
        VStack(alignment: .leading, spacing: 3) {
          Text(row.title).fontWeight(.semibold).foregroundStyle(Theme.ink)
          if let line = row.line { Text(line).foregroundStyle(Theme.muted).lineLimit(1) }
        }
        .padding(8).frame(maxWidth: .infinity, alignment: .leading)
      }
      .background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
      .clipShape(RoundedRectangle(cornerRadius: 6)).contentShape(Rectangle())
    }
    .simultaneousGesture(LongPressGesture().onEnded { _ in if hold { dispatch(.baseRowLongPressed(path: row.path)) } })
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

/// What a board's drag looks for under the finger: a column's tab, a column, a card.
private enum BoardItem: Hashable {
  case tab(String)
  case column(String)
  case card(String)
}

private struct BoardFrames: PreferenceKey {
  static let defaultValue: [BoardItem: CGRect] = [:]
  static func reduce(value: inout [BoardItem: CGRect], nextValue: () -> [BoardItem: CGRect]) {
    value.merge(nextValue(), uniquingKeysWith: { _, latest in latest })
  }
}

extension View {
  fileprivate func boardFrame(_ item: BoardItem) -> some View {
    background {
      GeometryReader { geo in
        Color.clear.preference(key: BoardFrames.self, value: [item: geo.frame(in: .named("board"))])
      }
    }
  }
}

/// The board's hold: it keeps timing while the card's button tracks the touch.
private final class BoardHold: UILongPressGestureRecognizer {
  override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}

/// A long press on a card, on the window: it outlives the card when edge paging scrolls it away.
private struct BoardPress: UIViewRepresentable {
  let accepts: (CGPoint) -> Bool
  let action: (UIGestureRecognizer.State, CGPoint) -> Void

  final class Marker: UIView, UIGestureRecognizerDelegate {
    var config: BoardPress?
    private lazy var press: UILongPressGestureRecognizer = {
      let press = BoardHold(target: self, action: #selector(handle(_:)))
      press.delegate = self
      return press
    }()

    override func didMoveToWindow() {
      super.didMoveToWindow()
      press.view?.removeGestureRecognizer(press)
      window?.addGestureRecognizer(press)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      // VoiceOver moves a card with the card's actions (its sheet's Move to…).
      let point = touch.location(in: self)
      return bounds.contains(point) && !UIAccessibility.isVoiceOverRunning && config?.accepts(point) == true
    }

    @objc private func handle(_ press: UILongPressGestureRecognizer) {
      config?.action(press.state, press.location(in: self))
    }
  }

  func makeUIView(context: Context) -> Marker {
    let view = Marker()
    view.isUserInteractionEnabled = false
    return view
  }

  func updateUIView(_ view: Marker, context: Context) { view.config = self }
}

/// A card held: where it comes from and where the finger is.
private struct CardDrag {
  let row: BaseRowView
  let origin: String
  let start: CGPoint
  var point: CGPoint
  var moved = false
}

/// A board: its columns as pages with their tabs, cards as in Cards. A tap opens a card; a long
/// press gives its sheet (Move to…, its file's actions); a long press then a drag onto a tab or a
/// column moves the card there, as Move to… does (`KanbanCardMoved`). Held at the screen's edge, a
/// card pages the board. The column shown is the core's New card column.
private struct BaseBoard: View {
  let grid: BaseGrid
  let base: BaseView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @State private var page: String?
  @State private var frames = BoardFrames.defaultValue
  @State private var drag: CardDrag?
  /// When the last hold ended: the card's button may report its tap just after.
  @State private var released = Date.distantPast
  @Environment(\.horizontalSizeClass) private var sizeClass

  /// The column the core shows: a card moved there, the one shown last.
  private var current: String? { page ?? grid.column ?? grid.groups.first?.key }

  var body: some View {
    let wide = sizeClass == .regular
    GeometryReader { geo in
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
                  .background(target == group.key ? Theme.accent.opacity(0.2) : Color.clear)
                  .overlay(alignment: .bottom) { if active { Theme.accent.frame(height: 2) } }
                  .contentShape(Rectangle())
              }
              .accessibilityIdentifier("kanban.tab." + (group.heading ?? ""))
              .accessibilityAddTraits(active ? .isSelected : [])
              .boardFrame(.tab(group.key))
            }
          }.padding(.horizontal, 8)
        }.scrollIndicators(.hidden)
        ScrollView(.horizontal) {
          LazyHStack(alignment: .top, spacing: wide ? 12 : 0) {
            ForEach(grid.groups, id: \.key) { group in
              ScrollView {
                LazyVStack(spacing: 8) {
                  ForEach(group.rows, id: \.path) { row in
                    Card(
                      row: row, base: base, frame: frame, dispatch: dispatch, key: "kanban.card.", hold: false,
                      opens: { drag == nil && Date.now.timeIntervalSince(released) > 0.5 })
                      .opacity(drag?.moved == true && drag?.row.path == row.path ? 0.4 : 1)
                      .boardFrame(.card(row.path))
                  }
                }.padding(8)
              }
              .containerRelativeFrame(.horizontal) { length, _ in wide ? min(300, length) : length }
              .background(
                target == group.key ? Theme.accent.opacity(0.2) : Theme.panel.opacity(0.5),
                in: RoundedRectangle(cornerRadius: 6)
              )
              .boardFrame(.column(group.key))
              .id(group.key)
            }
          }
          .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned(limitBehavior: .alwaysByOne))
        .scrollPosition(id: $page)
        .scrollIndicators(.hidden)
      }
      .background {
        BoardPress(
          accepts: { origin(at: $0) != nil },
          action: { phase, point in press(phase, at: point, bounds: geo.size) }
        )
      }
      .coordinateSpace(name: "board")
      .onPreferenceChange(BoardFrames.self) { frames = $0 }
      .overlay(alignment: .topLeading) {
        if let drag, drag.moved, drag.row.movable {
          Text(drag.row.title).themeFont(.interface, .subheadline).fontWeight(.semibold).lineLimit(1)
            .padding(8).background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
            .shadow(radius: 3).position(x: drag.point.x, y: drag.point.y - 28)
            .allowsHitTesting(false).accessibilityHidden(true)
        }
      }
      .task(id: edge(width: geo.size.width)) {
        let direction = edge(width: geo.size.width)
        guard direction != 0 else { return }
        while !Task.isCancelled {
          do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
          guard let index = grid.groups.firstIndex(where: { $0.key == current }),
            grid.groups.indices.contains(index + direction)
          else { return }
          withAnimation { page = grid.groups[index + direction].key }
        }
      }
    }
    .onChange(of: current, initial: true) { _, key in
      if let key { dispatch(.kanbanColumnShown(column: key)) }
    }
    .onChange(of: grid.column) { _, column in
      if let column, column != page { withAnimation { page = column } }
    }
  }

  /// The edge the held card pages towards: -1 at the leading edge, 1 at the trailing one.
  private func edge(width: CGFloat) -> Int {
    guard let drag, drag.row.movable, drag.moved, drag.point.x >= 0, drag.point.x <= width else { return 0 }
    if drag.point.x < 32 { return -1 }
    if drag.point.x > width - 32 { return 1 }
    return 0
  }

  /// The column under `point`: a tab first, then a column shown.
  private func destination(at point: CGPoint) -> String? {
    if let group = grid.groups.first(where: { frames[.tab($0.key)]?.contains(point) == true }) {
      return group.key
    }
    return grid.groups.first { frames[.column($0.key)]?.contains(point) == true }?.key
  }

  /// The column a held card would go to now, other than its own.
  private var target: String? {
    guard let drag, drag.row.movable, drag.moved, let key = destination(at: drag.point), key != drag.origin
    else { return nil }
    return key
  }

  /// The card under `point`, with its column.
  private func origin(at point: CGPoint) -> (BaseGroupView, BaseRowView)? {
    guard let group = grid.groups.first(where: { frames[.column($0.key)]?.contains(point) == true }),
      let row = group.rows.first(where: { frames[.card($0.path)]?.contains(point) == true })
    else { return nil }
    return (group, row)
  }

  private func press(_ phase: UIGestureRecognizer.State, at point: CGPoint, bounds: CGSize) {
    if phase == .began {
      guard let (group, row) = origin(at: point) else { return }
      drag = CardDrag(row: row, origin: group.key, start: point, point: point)
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
    } else if phase == .changed {
      guard var card = drag else { return }
      card.point = point
      if hypot(point.x - card.start.x, point.y - card.start.y) >= 8 { card.moved = true }
      drag = card
    } else if phase == .ended {
      defer {
        drag = nil
        released = .now
      }
      guard let card = drag else { return }
      if !card.moved {
        dispatch(.baseRowLongPressed(path: card.row.path))
      } else if card.row.movable, CGRect(origin: .zero, size: bounds).contains(point),
        let key = destination(at: point), key != card.origin
      {
        dispatch(.kanbanCardMoved(row: card.row.path, column: key))
      }
    } else if phase == .cancelled || phase == .failed {
      drag = nil
      released = .now
    }
  }
}
