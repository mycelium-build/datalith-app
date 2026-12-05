import SwiftUI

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

/// A row's title: a tap opens its file as a followed link.
struct RowTitle: View {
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
struct RowActions: ViewModifier {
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
struct BaseCell: View {
  let row: BaseRowView
  let column: String
  let index: Int
  let editor: BaseCellEditor?
  let dispatch: (Action) -> Void

  var body: some View {
    let cell = row.cells[index]
    if let editor, editor.row == row.path, editor.column == column {
      VStack(alignment: .leading, spacing: 2) {
        BaseCellField(editor: editor, dispatch: dispatch)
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

/// A group's heading, as a table, list and cards show it.
func heading(_ title: String) -> some View {
  Text(title).themeFont(.headings, .subheadline).fontWeight(.semibold)
    .foregroundStyle(Theme.muted).padding(.horizontal, 8).padding(.vertical, 6)
    .accessibilityAddTraits(.isHeader)
}

/// Summary entries: the label, the summary's name and its value.
func summaries(_ entries: [BaseSummaryView], title: String?) -> some View {
  Summaries(entries: entries, title: title)
}

/// Summary entries, one per line; at an accessibility text size, all on one line that scrolls
/// sideways, so the rows under them stay on the first screen.
struct Summaries: View {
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
struct BaseTable: View {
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
        // rows over the keyboard itself; the edited field scrolls itself above it (BaseCellField).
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
struct BaseLines: View {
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

/// A card, of Cards and of a board alike (decision 11): its cover, its title and one muted line.
struct Card: View {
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
struct BaseCards: View {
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
