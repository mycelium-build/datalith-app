import SwiftUI

private struct BoardCard: Codable, Transferable {
  let board: UUID
  let row: UInt32
  let column: Int

  static var transferRepresentation: some TransferRepresentation {
    CodableRepresentation(contentType: .data)
      .visibility(.ownProcess)
  }
}

struct BaseReader: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @Environment(\.openURL) private var openURL
  @ScaledMetric private var unit = Tokens.rowIos
  @ScaledMetric private var dragPreviewWidth = Tokens.rowIos * 5
  @Environment(\.dynamicTypeSize) private var typeSize
  @Environment(\.horizontalSizeClass) private var sizeClass
  @State private var media = NSCache<NSString, UIImage>()
  let file: Entry
  @State private var selected: String?
  @State private var views: [BaseViewName] = []
  @State private var request: BaseRequest?
  @State private var pages: BasePages?
  @State private var failure: String?
  @State private var skeleton = false
  @State private var rename = false
  @State private var name = ""

  var body: some View {
    let input = NoteRequest(
      path: file.path, source: vault.source, index: vault.catalog,
      generation: vault.generation)
    VStack(alignment: .leading, spacing: Tokens.space2) {
      if vault.olderCopy { Text(text(key: .olderCopy)).font(.caption) }
      if vault.cell == nil {
        ViewThatFits(in: .horizontal) {
          HStack(spacing: Tokens.space2) {
            FileTitle(file: file, singleLine: true)
            Spacer(minLength: 0)
            viewSelector
          }
          VStack(alignment: .trailing, spacing: Tokens.space2) {
            FileTitle(file: file)
            viewSelector
          }
        }
        .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
        .padding(.horizontal, Tokens.space4)
      }
      if let backup = vault.pendingCell {
        VStack(alignment: .leading) {
          let draft = backup.path + " · " + backup.label + "\n" + backup.text
          ScrollView {
            Text(draft).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
          }.frame(maxHeight: unit + Tokens.space6)
          HStack(spacing: Tokens.space4) {
            ShareLink(item: draft) { Text(text(key: .exportDraft)) }
            Button(text(key: .discard), role: .destructive) { vault.discardPendingCell() }
          }.disabled(vault.busy)
        }.padding(Tokens.space2).background(Color(rgba: colors.surfaceBar))
      }
      if let failure {
        ScrollView { Text(failure).textSelection(.enabled).padding(Tokens.space4) }
      } else if let pages {
        let info = pages.info
        if info.omitted > 0, vault.cell == nil {
          Text(showingText(shown: UInt64(info.count), total: info.total))
            .font(.caption).padding(.horizontal, Tokens.space4)
        }
        let kind = views[Int(info.selected)].kind
        if kind == .graph, let graph = pages.request.graph() {
          BaseGraph(graph: graph).id(ObjectIdentifier(pages))
        } else if kind == .kanban, !pages.groups.isEmpty, let layout = pages.request.cardLayout() {
          board(pages, layout: layout, input: input).clipped().id(selected)
        } else if info.count == 0 {
          Text(text(key: .noMatchingFiles)).padding(Tokens.space4)
        } else if kind == .cards, let layout = pages.request.cardLayout() {
          cardGrid(pages, layout: layout, input: input).id(selected)
        } else {
          rows(pages, table: kind == .table).clipped().id(selected)
        }
      } else {
        ProgressView(text(key: .loadingBase)).padding(Tokens.space4)
        if skeleton {
          ForEach(0..<4, id: \.self) { _ in
            Rectangle().fill(Color(rgba: colors.surfaceSunken)).frame(height: Tokens.rowIos)
          }
        }
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .alert(text(key: .rename), isPresented: $rename) {
      TextField(text(key: .name), text: $name)
      Button(text(key: .rename)) { vault.perform(.rename(file, name)) }
      Button(text(key: .cancel), role: .cancel) {}
    }
    .task(id: Query(input: input, name: selected, failed: vault.indexState == .error)) {
      await load(input)
    }
    .onAppear {
      selected = vault.page.baseView
      vault.restoreCell()
    }
    .focusedSceneValue(\.changeBaseView, KeyboardAction { delta in
      guard let pages, !views.isEmpty else { return }
      let next = (Int(pages.info.selected) + views.count + delta) % views.count
      selected = views[next].name
    })
    .onChange(of: selected) { vault.page.baseView = selected }
    .onDisappear { if vault.cell == nil { request?.cancel() } }
  }

  private struct Query: Equatable {
    let input: NoteRequest
    let name: String?
    let failed: Bool
  }

  @ViewBuilder private var viewSelector: some View {
    if let current = pages.map({ views[Int($0.info.selected)].name }) ?? selected ?? views.first?.name {
      Menu {
        ForEach(views.indices, id: \.self) { i in
          let view = views[i]
          Button {
            selected = view.name
          } label: {
            Label {
              Text(view.name)
            } icon: {
              Pixel(view.kind == .graph ? "graph" : view.name == current ? "check" : "base").image
            }
          }
          .accessibilityAddTraits(view.name == current ? .isSelected : [])
        }
        Divider()
        Button {
          name = (file.path as NSString).lastPathComponent
          rename = true
        } label: {
          commandLabel(.rename, "pen")
        }.disabled(vault.readOnly || vault.pendingCell != nil)
      } label: {
        HStack {
          Text(current).bold().lineLimit(1)
          Pixel("chevron-down", Tokens.iconSm)
        }
        .frame(minHeight: Tokens.rowIos)
      }
      .accessibilityHint(text(key: .views))
    }
  }

  private func load(_ input: NoteRequest) async {
    if let cell = vault.cell {
      if pages == nil, let info = cell.request.info() {
        request = cell.request
        views = cell.request.views()
        selected = views[Int(info.selected)].name
        let current = cell.request
        pages = await Task.detached { BasePages(current, info: info) }.value
      }
      return
    }
    request?.cancel()
    media = NSCache()
    media.totalCostLimit = 32 * 1024 * 1024
    pages = nil
    failure = nil
    skeleton = false
    guard let index = input.index else {
      views = []
      if vault.indexState == .error { failure = text(key: .noCatalog) }
      return
    }
    guard let next = await index.readableBase(
      source: input.source, selectedName: selected, showProgress: { skeleton = true }
    ) else { return }
    request = next
    views = next.views()
    if let selected, !views.contains(where: { $0.name == selected }) {
      self.selected = nil
      return
    }
    guard let info = next.info(), views.indices.contains(Int(info.selected)) else {
      failure = next.issue()?.explanation ?? text(key: .noCatalog)
      return
    }
    let result = await Task.detached { BasePages(next, info: info) }.value
    if !Task.isCancelled { pages = result }
  }

  @State private var scrollX: CGFloat = 0
  @State private var tablePosition = ScrollPosition()

  private var columnRule: some View {
    Rectangle().fill(Color(rgba: colors.border)).frame(width: Tokens.borderWidth)
  }

  private func rows(_ pages: BasePages, table: Bool) -> some View {
    GeometryReader { geo in
      let columns = BaseTable(pages.info.columns, table: table)
      let widths = columns.widths(pages.measuredWidths, viewport: geo.size.width, unit: unit)
      scrollingRows(pages, table: table, columns: columns, widths: widths, viewport: geo.size.width)
    }
  }

  private func scrollingRows(
    _ pages: BasePages, table: Bool, columns: BaseTable, widths: [CGFloat], viewport: CGFloat
  ) -> some View {
    let info = pages.info
    let room = viewport - (columns.pinned.map { widths[$0] } ?? 0)
    let editRange: ClosedRange<CGFloat>? = vault.cell.flatMap { draft in
      guard table, draft.request === pages.request,
        let index = columns.order.firstIndex(of: Int(draft.column))
      else { return nil }
      let start = columns.order.prefix(index).filter { $0 != columns.pinned }
        .reduce(CGFloat.zero) { $0 + widths[$1] }
      return (start - (room - widths[Int(draft.column)]))...start
    }
    func revealField() {
      guard let editRange, !editRange.contains(scrollX) else { return }
      tablePosition.scrollTo(x: max(0, min(max(scrollX, editRange.lowerBound), editRange.upperBound)))
    }
    return ScrollView(table ? [.horizontal, .vertical] : .vertical) {
      LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
        Section {
          if pages.groups.isEmpty {
            records(pages, table: table, columns: columns, widths: widths, start: 0, count: info.count)
          } else {
            ForEach(pages.groups.indices, id: \.self) { i in
              let group = pages.groups[i]
              groupTitle(group).frame(width: viewport).pinLeading(table)
              records(pages, table: table, columns: columns, widths: widths,
                      start: group.offset, count: group.count)
              summary(group.summaries).frame(width: viewport, alignment: .leading).pinLeading(table)
            }
          }
          summary(info.summaries).frame(width: viewport, alignment: .leading).pinLeading(table)
        } header: {
          if table {
            HStack(spacing: 0) {
              ForEach(columns.order, id: \.self) { i in
                let fixed = columns.pinned == i
                Text(info.columns[i].label).font(.caption).foregroundStyle(.secondary)
                  .padding(Tokens.space2)
                  .lineLimit(fixed ? 2 : nil)
                  .frame(width: widths[i], alignment: .leading)
                  .frame(maxHeight: .infinity, alignment: .leading)
                  .background(Color(rgba: colors.surface))
                  .overlay(alignment: .trailing) { columnRule }
                  .offset(x: fixed ? scrollX : 0)
                  .zIndex(fixed ? 1 : 0)
              }
            }
            .frame(minWidth: viewport, alignment: .leading)
            .background(Color(rgba: colors.surface))
            .overlay(alignment: .bottom) { Divider() }
          }
        }
      }
    }.scrollEdgeEffectStyle(.hard, for: .vertical)
      .rememberPosition(vault.page, view: selected, position: $tablePosition)
      .onChange(of: editRange, initial: true) { revealField() }
      .onChange(of: viewport) { revealField() }
      .onScrollGeometryChange(for: CGFloat.self) { geometry in
        table ? geometry.contentOffset.x + geometry.contentInsets.leading : 0
      } action: { _, x in scrollX = x }
  }

  @ViewBuilder private func summary(_ values: [BaseSummary]) -> some View {
    if !values.isEmpty {
      VStack(alignment: .leading) {
        Text(text(key: .summary)).bold()
        ForEach(values.indices, id: \.self) { i in
          let item = values[i]
          Text([item.label, item.title, item.text].joined(separator: " · "))
        }
      }.font(.caption).padding(Tokens.space3)
    }
  }

  private func records(
    _ pages: BasePages, table: Bool, columns: BaseTable, widths: [CGFloat], start: UInt32, count: UInt32
  ) -> some View {
    let info = pages.info
    let stack =
      !table
      && (info.indentProperties || typeSize.isAccessibilitySize
        || (sizeClass == .compact && info.columns.count > 3))
    let layout =
      stack
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
      : AnyLayout(HStackLayout(spacing: 0))
    let height: CGFloat =
      switch info.rowHeight {
      case "extra tall": unit * 2
      case "tall": unit + Tokens.space6
      case "medium": unit + Tokens.space2
      default: Tokens.rowIos
      }
    return ForEach(Int(start)..<Int(start + count), id: \.self) { index in
      VStack(spacing: 0) {
        if let row = pages.row(UInt32(index)) {
          HStack(alignment: .top, spacing: table ? 0 : Tokens.space2) {
            if !table, info.markers != "none" {
              Text(info.markers == "numbers" ? String(index - Int(start) + 1) + "." : "•")
                .padding(.vertical, Tokens.space3)
            }
            layout {
              ForEach(columns.order, id: \.self) { i in
                let fixed = columns.pinned == i
                let column = info.columns[i]
                let title = column.source == "file.name"
                if !table, !stack, i > 0, let separator = info.separators {
                  Text(separator).foregroundStyle(.secondary)
                }
                HStack(alignment: .firstTextBaseline, spacing: Tokens.space1) {
                  if stack, i > 0 {
                    Text(column.label).font(.caption).foregroundStyle(.secondary)
                  }
                  cellView(pages, row: row, column: i, title: title)
                    .font(title ? .body.bold() : table ? .body : .callout)
                }
                .padding(.leading, stack && i > 0 ? Tokens.space4 : 0)
                .padding(.horizontal, table ? Tokens.space2 : 0)
                .lineLimit(fixed ? 2 : nil)
                .frame(width: table ? widths[i] : nil, alignment: .leading)
                .frame(maxWidth: table ? nil : .infinity, minHeight: height, alignment: .leading)
                .frame(maxHeight: table ? .infinity : nil, alignment: .leading)
                .background { if fixed { Color(rgba: colors.surface) } }
                .overlay(alignment: .trailing) { if table { columnRule } }
                .pinLeading(fixed)
              }
            }
          }.padding(.horizontal, table ? 0 : Tokens.space3)
          Divider()
        }
      }
    }
  }

  @ViewBuilder private func cellView(_ pages: BasePages, row: BaseRecord, column: Int, title: Bool)
    -> some View
  {
    let cell = row.cells[column]
    if let draft = vault.cell, draft.request === pages.request,
      draft.row == row.index, draft.column == UInt32(column)
    {
      CellField(draft: draft)
    } else if cell.links.isEmpty && !cell.editable {
      value(cell, title: title)
    } else if cell.links.isEmpty {
      Button {
        vault.beginCell(pages.request, record: row, column: column)
      } label: {
        value(cell, title: title).frame(
          maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading
        )
        .contentShape(Rectangle())
      }.buttonStyle(.plain).disabled(vault.cell != nil)
    } else {
      HStack {
        value(cell, title: title)
        if cell.editable {
          Button {
            vault.beginCell(pages.request, record: row, column: column)
          } label: {
            commandLabel(.edit, "pen")
          }.labelStyle(.iconOnly)
        }
      }.disabled(vault.cell != nil)
    }
  }

  @ViewBuilder private func value(_ cell: BaseCell, title: Bool) -> some View {
    if cell.links.isEmpty {
      Text(cell.text.isEmpty ? "–" : cell.text)
    } else {
      VStack(alignment: .leading) {
        ForEach(cell.links.indices, id: \.self) { i in
          let link = cell.links[i]
          Button {
            open(link.destination)
          } label: {
            Text(link.label).multilineTextAlignment(.leading).underline(!title)
          }.buttonStyle(.plain)
            .foregroundStyle(Color(rgba: title ? colors.text : colors.textLink))
        }
      }
    }
  }

  private func cardGrid(_ pages: BasePages, layout: BaseCardLayout, input: NoteRequest) -> some View
  {
    ScrollView {
      LazyVGrid(
        columns: [
          GridItem(
            .adaptive(minimum: max(unit * 3, CGFloat(layout.width))), spacing: Tokens.space3,
            alignment: .top)
        ],
        alignment: .leading, spacing: Tokens.space3
      ) {
        if pages.groups.isEmpty {
          cards(pages, layout: layout, input: input, start: 0, count: pages.info.count)
        } else {
          ForEach(pages.groups.indices, id: \.self) { i in
            let group = pages.groups[i]
            Section {
              cards(pages, layout: layout, input: input, start: group.offset, count: group.count)
            } header: {
              groupTitle(group)
            } footer: {
              summary(group.summaries)
            }
          }
        }
      }
      summary(pages.info.summaries)
    }
    .rememberPosition(vault.page, view: selected)
    .padding(.horizontal, Tokens.space4)
  }

  private func groupTitle(_ group: BaseGroup) -> some View {
    HStack(alignment: .firstTextBaseline) {
      Text(group.label).font(.headline)
      Text(group.count.formatted()).font(.caption).foregroundStyle(.secondary)
    }
    .padding(Tokens.space2).frame(maxWidth: .infinity, alignment: .leading)
    .background(Color(rgba: colors.surfaceSunken))
  }

  @State private var boardPosition = ScrollPosition(idType: Int.self)
  @State private var landing: String?
  @State private var origin: Int?
  @State private var highlighted: Int?
  @State private var moving: BaseRecord?

  private func board(_ pages: BasePages, layout: BaseCardLayout, input: NoteRequest) -> some View {
    GeometryReader { proxy in
      let available = proxy.size.width
      let preferred = max(unit * 4, CGFloat(layout.width))
      let fitting = max(1, min(pages.groups.count, Int((available / preferred).rounded())))
      let width = sizeClass == .compact && pages.groups.count > 1
        ? available * 0.8 : available / CGFloat(fitting)
      ScrollView(.horizontal) {
        LazyHStack(alignment: .top, spacing: 0) {
          ForEach(pages.groups.indices, id: \.self) { i in
            let group = pages.groups[i]
            let target = UInt32(i)
            let active = highlighted == i && origin != nil && origin != i
            let accent = Color(rgba: colors.accent)
            VStack(alignment: .leading, spacing: Tokens.space2) {
              groupTitle(group)
              if active {
                Rectangle().fill(accent.opacity(0.12)).frame(height: Tokens.space6)
              }
              ScrollView {
                LazyVStack(alignment: .leading, spacing: Tokens.space3) {
                  cards(
                    pages, layout: layout, input: input, start: group.offset, count: group.count,
                    column: i)
                  summary(group.summaries)
                }
              }
              .rememberPosition(vault.page, view: selected, column: i)
              let reason = pages.createReason(target)
              Button {
                vault.changeBoard(pages, column: target)
              } label: {
                commandLabel(.new, "plus").frame(minHeight: Tokens.rowIos)
              }
              .accessibilityValue(group.label)
              .layoutPriority(1)
              .disabled(reason != nil)
              if let reason { Text(reason).foregroundStyle(.secondary).font(.caption) }
            }
            .padding(.horizontal, Tokens.space2).frame(width: width, height: proxy.size.height)
            .overlay {
              if active { Rectangle().strokeBorder(accent, lineWidth: Tokens.focusWidth) }
            }
            .contentShape(Rectangle())
            .dropDestination(for: BoardCard.self) { cards, _ in
              guard cards.count == 1, let card = cards.first, card.board == pages.id,
                card.column != i, let row = pages.row(card.row) else { return }
              landing = group.label
              vault.changeBoard(pages, column: target, moving: row)
            }
            .dropConfiguration { _ in
              .init(operation: origin == i || origin == nil ? .cancel : .move)
            }
            .onDropSessionUpdated { session in
              switch session.phase {
              case .entering, .active: highlighted = i
              default:
                if highlighted == i { highlighted = nil }
              }
            }
          }
        }.scrollTargetLayout()
      }
      .scrollTargetBehavior(.viewAligned(limitBehavior: .never, anchor: .leading))
      .accessibilityIdentifier("kanban")
      .rememberPosition(vault.page, view: selected, position: $boardPosition)
      .onAppear {
        if let landing, let index = pages.groups.firstIndex(where: { $0.label == landing }) {
          boardPosition.scrollTo(id: index, anchor: .leading)
        }
        landing = nil
      }
      .onDisappear {
        moving = nil
        highlighted = nil
        origin = nil
      }
      .confirmationDialog(text(key: .moveTo), isPresented: Binding(
        get: { moving != nil }, set: { if !$0 { moving = nil } }
      ), presenting: moving) { row in
        destinations(pages, row: row)
      }
    }
  }

  private func cards(
    _ pages: BasePages, layout: BaseCardLayout, input: NoteRequest, start: UInt32, count: UInt32,
    column: Int? = nil
  ) -> some View {
    ForEach(Int(start)..<Int(start + count), id: \.self) { i in
      if let row = pages.row(UInt32(i)) {
        let card = cardView(pages, row: row, layout: layout, input: input, column: column)
        if let column {
          if let reason = pages.moveRestriction(row, from: column) {
            card.highPriorityGesture(LongPressGesture().onEnded { _ in vault.error = reason })
              .accessibilityHint(reason)
          } else {
            card
              .draggable(BoardCard(board: pages.id, row: row.index, column: column)) {
                Text(cardName(pages, row: row))
                  .font(.title.bold()).lineLimit(2)
                  .padding(Tokens.space3)
                  .frame(width: dragPreviewWidth, alignment: .leading)
                  .background(Color(rgba: colors.surface))
              }
              .dragConfiguration(.init(
                operationsWithinApp: .init(allowMove: true),
                operationsOutsideApp: .init(allowCopy: false)))
              .onDragSessionUpdated { session in
                switch session.phase {
                case .initial, .active: origin = column
                default: origin = nil
                }
              }
              .contextMenu {
                Menu(text(key: .moveTo)) { destinations(pages, row: row) }
                Button((row.path as NSString).lastPathComponent) { open(.local(path: row.path)) }
              }
          }
        } else {
          card
        }
      }
    }
  }

  private func destinations(_ pages: BasePages, row: BaseRecord) -> some View {
    ForEach(pages.groups.indices, id: \.self) { i in
      let group = pages.groups[i]
      let reason = pages.request.moveCardError(row: row.index, column: UInt32(i))
      Button {
        vault.changeBoard(pages, column: UInt32(i), moving: row)
      } label: {
        if row.index >= group.offset && row.index < group.offset + group.count {
          Label { Text(group.label) } icon: { Pixel("check").image }
        } else {
          Text(group.label)
          if let reason { Text(reason) }
        }
      }.disabled(reason != nil)
    }
  }

  private func cardName(_ pages: BasePages, row: BaseRecord) -> String {
    let title = pages.info.columns.firstIndex { $0.source == "file.name" }
    return title.map { row.cells[$0].text } ?? (row.path as NSString).lastPathComponent
  }

  private func cardView(
    _ pages: BasePages, row: BaseRecord, layout: BaseCardLayout, input: NoteRequest, column: Int?
  ) -> some View {
    let columns = pages.info.columns
    let title = columns.firstIndex { $0.source == "file.name" }
    let name = cardName(pages, row: row)
    return VStack(alignment: .leading, spacing: 0) {
      if let destination = row.image {
        NoteImage(
          destination: destination, label: name, request: input, cache: media,
          noteVisible: false, cover: layout
        )
        .id(destination)
      }
      VStack(alignment: .leading, spacing: Tokens.space2) {
        Button {
          open(.local(path: row.path))
        } label: {
          Text(name).font(.headline).multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
            .contentShape(Rectangle())
        }.buttonStyle(.plain)
        .accessibilityActions {
          if let column {
            Button(text(key: .moveTo)) {
              if let reason = pages.moveRestriction(row, from: column) {
                vault.error = reason
              } else {
                moving = row
              }
            }
          }
        }
        ForEach(row.cells.indices, id: \.self) { i in
          if i != title, columns[i].source != layout.imageProperty {
            VStack(alignment: .leading, spacing: Tokens.spaceHalf) {
              Text(columns[i].label).foregroundStyle(.secondary).font(.caption)
              value(row.cells[i], title: false).font(.callout)
            }
          }
        }
      }
      .padding(Tokens.space3)
      .frame(
        maxWidth: .infinity, minHeight: layout.bodyHeight.map { CGFloat($0) },
        alignment: .topLeading)
    }
    .background(Color(rgba: colors.surface))
    .overlay(Rectangle().strokeBorder(Color(rgba: colors.border), lineWidth: Tokens.borderWidth))
  }

  private func open(_ destination: Destination) {
    switch destination {
    case .local(let path):
      if let entry = vault.entries.first(where: { $0.path.utf8.elementsEqual(path.utf8) }) {
        vault.select(entry)
      } else {
        vault.error = text(key: .linkMissing)
      }
    case .external(let raw):
      if let url = URL(string: raw), ["https", "http"].contains(url.scheme?.lowercased()) {
        openURL(url)
      } else {
        vault.error = text(key: .unsupported)
      }
    case .missing: vault.error = text(key: .linkMissing)
    case .loading: vault.error = text(key: .stillLoading)
    case .failed: vault.error = text(key: .unavailable)
    }
  }
}

private extension View {
  @ViewBuilder func pinLeading(_ pinned: Bool) -> some View {
    if pinned {
      visualEffect { content, geometry in
        content.offset(x: -geometry.frame(in: .scrollView).minX)
      }.zIndex(1)
    } else {
      self
    }
  }
}

private struct CellField: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  let draft: CellDraft

  var body: some View {
    TextField(
      draft.label,
      text: Binding(
        get: { draft.value },
        set: { value in
          do { try draft.edit(value) } catch { vault.error = text(key: .unavailable) }
        })
    )
    .focused($focused)
    .tint(Color(rgba: colors.accent))
    .padding(Tokens.space2)
    .overlay(Rectangle().strokeBorder(Color(rgba: colors.accent), lineWidth: Tokens.focusWidth))
    .onSubmit { vault.saveCell() }
    .onAppear { focused = true }
    .onChange(of: focused) { draft.focused = focused }
    .onDisappear { draft.focused = false }
    .onChange(of: vault.busy) { if !vault.busy { focused = true } }
  }
}
