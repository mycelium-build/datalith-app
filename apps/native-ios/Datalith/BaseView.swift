import SwiftUI

struct BaseView: View {
  let model: AppModel
  @Bindable var state: BasePresentation
  let path: String
  @Environment(\.colorScheme) private var scheme
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.horizontalSizeClass) private var horizontalSize

  private struct Request: Equatable {
    let presentation: ObjectIdentifier
    let view: String?
    let size: DynamicTypeSize
    let catalog: Int
    let revision: Int
    let face: String
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let name = state.selected, !state.views.isEmpty {
        Button {
          if state.cell != nil {
            Task { await state.commit(model: model) }
          } else {
            state.picker = true
          }
        } label: {
          HStack {
            Text(name).fontWeight(.semibold)
            Pixel("chevron-down")
          }.frame(minHeight: 44).padding(.horizontal, 12).contentShape(Rectangle())
        }.accessibilityIdentifier("base.viewPicker")
        Theme.border.frame(height: 1)
      }
      switch state.state {
      case .loading: message("Loading Base…")
      case .empty(let text): message(text)
      case .definitionError(let text), .queryError(let text):
        VStack {
          Text(text).foregroundStyle(Theme.danger)
          if model.definitionWritable {
            Button("Edit definition") { model.beginEditing(at: 0) }.foregroundStyle(Theme.accent)
          }
        }.padding().frame(maxWidth: .infinity, maxHeight: .infinity)
      case .ready(let snapshot):
        switch snapshot.layout {
        case .list(let items, let markers, let indent, let separator):
          list(snapshot, items: items, markers: markers, indent: indent, separator: separator)
        case .cards: cards(snapshot)
        case .table(let height):
          if UIDevice.current.userInterfaceIdiom == .phone && size.isAccessibilitySize {
            stackedTable(snapshot)
          } else {
            table(snapshot, height: CGFloat(height))
          }
        case .kanban:
          KanbanView(model: model, state: state, snapshot: snapshot, path: path)
            .id(snapshot.view.name)
        case .graph:
          if let scene = state.graph {
            BaseGraphView(model: model, state: state, scene: scene)
          }
        }
      }
    }
    .buttonStyle(.plain)
    .task(
      id: Request(
        presentation: ObjectIdentifier(state), view: state.selected, size: size, catalog: model.catalogRevision, revision: state.revision,
        face: ThemeLibrary.shared.family(.interface, in: ThemeLibrary.shared.current(ThemeMode(scheme))))
    ) {
      guard let service = model.service else { return }
      let metrics = BaseMetrics(ThemeFonts.ui(.interface, traits: UITraitCollection(userInterfaceStyle: scheme == .dark ? .dark : .light)))
      do {
        while !Task.isCancelled {
          let (views, name, result) = try await service.evaluateBase(
            path, selected: state.selected, metrics: metrics)
          try Task.checkCancellation()
          state.views = views
          state.selected = name
          state.install(result, definition: model.source)
          if let row = state.rowPath, case .ready(let snapshot) = result,
            !snapshot.rows.contains(where: { $0.path == row })
          {
            state.rowPath = nil
          }
          guard case .loading = result else { return }
          try await Task.sleep(for: .milliseconds(120))
        }
      } catch {
        if !Task.isCancelled {
          state.views = []
          state.install(.definitionError(message: fileMessage(error)), definition: model.source)
        }
      }
    }
    .paneSheet(isPresented: $state.picker) {
      List(state.views, id: \.name) { view in
        Button {
          state.select(view.name)
          state.picker = false
        } label: {
          HStack {
            Pixel(icon(view.kind))
            Text(view.name)
            Spacer()
            if state.selected == view.name { Pixel("check") }
          }.frame(minHeight: 44).contentShape(Rectangle())
        }.accessibilityAddTraits(state.selected == view.name ? .isSelected : []).listRowBackground(Theme.panel)
      }.themedSheet().presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
    }
    .paneSheet(
      isPresented: Binding(get: { state.rowPath != nil }, set: { if !$0 { state.rowPath = nil } })
    ) {
      if case .ready(let snapshot) = state.state,
        let row = snapshot.rows.first(where: { $0.path == state.rowPath })
      {
        ThemedForm {
          Button(row.name) { open(row) }.themeFont(.headings, .headline, size: 20).foregroundStyle(
            Color(uiColor: Theme.link))
          ForEach(snapshot.columns.indices, id: \.self) { i in
            VStack(alignment: .leading, spacing: 4) {
              Text(snapshot.columns[i].label).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
              value(snapshot, row: row, index: i, form: true)
            }
          }
        }.themedSheet().interactiveDismissDisabled(state.cell != nil)
          .presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
      }
    }
  }

  private func icon(_ kind: BaseViewKind) -> String {
    switch kind {
    case .table: "base"
    case .list: "menu"
    case .cards: "image"
    case .kanban: "layout-dashboard"
    case .graph: "graph"
    }
  }

  private func message(_ text: String) -> some View {
    Text(text).foregroundStyle(Theme.muted).padding().frame(
      maxWidth: .infinity, maxHeight: .infinity)
  }

  private func open(_ row: BaseViewRow) {
    guard !model.rowTouchMoved, state.cell == nil else { return }
    state.rowPath = nil
    Task { await model.navigate(row.path, via: .follow) }
  }

  private func titleIndex(_ snapshot: BaseViewSnapshot) -> Int? {
    snapshot.columns.firstIndex { $0.source == "file.name" }
      ?? snapshot.columns.firstIndex { $0.source == "title" }
  }

  private func name(_ row: BaseViewRow, text: String) -> some View {
    interactive(
      Text(text.isEmpty ? row.name : text).foregroundStyle(Color(uiColor: Theme.link)),
      row: row, action: { open(row) })
  }

  @ViewBuilder private func interactive<Label: View>(
    _ label: Label, row: BaseViewRow, action: (() -> Void)?
  ) -> some View {
    let content = label.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
      .contentShape(Rectangle())
      .pointerHighlight()
      .gesture(
        LongPressGesture().exclusively(before: TapGesture()).onEnded { result in
          guard state.cell == nil, !model.rowTouchMoved else { return }
          switch result {
          case .first: state.rowPath = row.path
          case .second: action?()
          }
        }
      )
      .accessibilityAction(named: "Row properties") { state.rowPath = row.path }
    if let action {
      content.accessibilityAddTraits(.isButton).accessibilityAction { action() }
    } else {
      content
    }
  }

  @ViewBuilder private func value(
    _ snapshot: BaseViewSnapshot, row: BaseViewRow, index: Int, form: Bool = false, includeLabel: Bool = false
  ) -> some View {
    let column = snapshot.columns[index]
    let cell = row.cells[index]
    let id = BaseCellID(path: row.path, property: column.source)
    if state.cell == id && (state.rowPath != nil) == form
      && (cell.kind != .boolean || state.validation != nil)
    {
      VStack(alignment: .leading) {
        BaseCellField(state: state, label: column.label, numeric: cell.kind == .number) {
          Task { await state.commit(model: model) }
        }.frame(
          minWidth: 96,
          minHeight: max(44, ThemeFonts.ui(.interface).lineHeight + 10))
        if let message = state.validation {
          Text(message).themeFont(.interface, .caption1).foregroundStyle(Theme.danger)
        }
      }
    } else {
      let edit: (() -> Void)? =
        cell.editable
        ? {
          state.start(row: row, column: column, value: cell)
          if cell.kind == .boolean { Task { await state.commit(model: model) } }
        } : nil
      let display = includeLabel ? column.label + ": " + cell.display : cell.display
      let label = Text(verbatim: display).fixedSize(horizontal: false, vertical: true)
      if form {
        if let edit {
          Button(action: edit) {
            label.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(
              Rectangle())
          }
          .accessibilityLabel(column.label + ", " + cell.display)
        } else {
          label
        }
      } else {
        interactive(label, row: row, action: edit).accessibilityLabel(
          column.label + ", " + cell.display)
      }
    }
  }

  private func group(_ group: BaseGroup) -> some View {
    Text("\(group.label) (\(group.count))").themeFont(.headings, .subheadline).fontWeight(.semibold)
      .foregroundStyle(Theme.muted).padding(.horizontal, 8).padding(.vertical, 6)
  }

  private func summary(_ entries: [BaseSummary]) -> some View {
    VStack(alignment: .leading, spacing: 2) {
      Text("Summary").fontWeight(.semibold)
      ForEach(entries, id: \.source) { item in
        Text("\(item.label) · \(item.title)  \(item.text)")
      }
    }.themeFont(.interface, .subheadline).foregroundStyle(Theme.muted).padding(10)
      .frame(maxWidth: .infinity, alignment: .leading).background(Theme.mutedSurface)
  }

  private func stackedTable(_ snapshot: BaseViewSnapshot) -> some View {
    let title = titleIndex(snapshot)
    let details = snapshot.columns.indices.filter { $0 != title }
    func rows(_ slice: ArraySlice<BaseViewRow>) -> some View {
      ForEach(slice, id: \.path) { row in
        VStack(alignment: .leading, spacing: 0) {
          name(row, text: title.map { row.cells[$0].display } ?? row.name)
            .lineLimit(3)
          ForEach(details, id: \.self) { i in
            HStack(alignment: .firstTextBaseline, spacing: 8) {
              Text(snapshot.columns[i].label).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
                .accessibilityHidden(true)
              value(snapshot, row: row, index: i)
            }
          }
        }.padding(.horizontal, 8).padding(.vertical, 4)
        Theme.border.frame(height: 1)
      }
    }
    func summaries(_ entries: [BaseSummary]) -> some View {
      let visible = snapshot.columns.compactMap { column in
        entries.first { $0.source == column.source }
      }
      return ForEach(visible, id: \.source) { item in
        Text("\(item.label)  \(item.text)").themeFont(.interface, .subheadline)
          .foregroundStyle(Theme.muted).padding(.horizontal, 8)
          .frame(maxWidth: .infinity, alignment: .leading).background(Theme.panel)
          .accessibilityLabel("\(item.label), \(item.title), \(item.text)")
      }
    }
    return ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if snapshot.groups.isEmpty {
          rows(snapshot.rows[...])
        } else {
          ForEach(snapshot.groups, id: \.start) { section in
            group(section)
            summaries(section.summaries)
            let first = Int(section.start)
            rows(snapshot.rows[first..<first + Int(section.count)])
          }
        }
        summaries(snapshot.summaries)
      }
    }
  }

  private func table(_ snapshot: BaseViewSnapshot, height: CGFloat) -> some View {
    GeometryReader { geo in
      let title = titleIndex(snapshot)
      let order = [title ?? -1] + snapshot.columns.indices.filter { $0 != title }
      ScrollView(.horizontal) {
        ScrollView(.vertical) {
          LazyVStack(alignment: .leading, spacing: 0) {
            tableLine(snapshot, order: order, width: geo.size.width, background: Theme.panel) { i in
              Text(i < 0 ? "name" : snapshot.columns[i].label).themeFont(.interface, .subheadline).fontWeight(.semibold)
                .foregroundStyle(Theme.muted).frame(minHeight: 36)
            }
            if snapshot.groups.isEmpty {
              tableRows(
                snapshot, rows: snapshot.rows[...], order: order, width: geo.size.width,
                height: height)
            } else {
              ForEach(snapshot.groups, id: \.start) { section in
                group(section).pinnedBaseColumn().frame(maxWidth: .infinity, alignment: .leading)
                  .background(Theme.panel)
                tableSummary(
                  section.summaries, snapshot: snapshot, order: order, width: geo.size.width)
                let first = Int(section.start)
                tableRows(
                  snapshot, rows: snapshot.rows[first..<first + Int(section.count)], order: order,
                  width: geo.size.width, height: height)
              }
            }
            tableSummary(
              snapshot.summaries, snapshot: snapshot, order: order, width: geo.size.width)
          }.frame(minWidth: geo.size.width, alignment: .leading)
        }
      }
    }
  }

  private func tableRows(
    _ snapshot: BaseViewSnapshot, rows: ArraySlice<BaseViewRow>, order: [Int], width: CGFloat,
    height: CGFloat
  ) -> some View {
    ForEach(rows, id: \.path) { row in
      tableLine(snapshot, order: order, width: width, background: Theme.canvas) { i in
        Group {
          if i == order.first {
            name(row, text: i < 0 ? row.name : row.cells[i].display)
          } else {
            value(snapshot, row: row, index: i)
          }
        }.frame(minHeight: height, alignment: .leading)
      }
    }
  }

  @ViewBuilder private func tableSummary(
    _ entries: [BaseSummary], snapshot: BaseViewSnapshot, order: [Int], width: CGFloat
  ) -> some View {
    if !entries.isEmpty {
      tableLine(snapshot, order: order, width: width, background: Theme.panel) { i in
        if i >= 0, let item = entries.first(where: { $0.source == snapshot.columns[i].source }) {
          VStack(alignment: .leading) {
            Text(item.title).themeFont(.interface, .caption1)
            Text(item.text).themeFont(.interface, .subheadline)
          }.foregroundStyle(Theme.muted).frame(minHeight: 44)
        } else {
          Color.clear.frame(height: 44)
        }
      }
    }
  }

  private func tableLine<Cell: View>(
    _ snapshot: BaseViewSnapshot, order: [Int], width: CGFloat,
    background: Color, @ViewBuilder cell: @escaping (Int) -> Cell
  ) -> some View {
    HStack(alignment: .top, spacing: 0) {
      ForEach(order, id: \.self) { i in
        let natural = CGFloat(i < 0 ? 128 : snapshot.columns[i].width)
        let sticky = i == order.first
        let content = cell(i).padding(.horizontal, 8)
          .frame(
            width: sticky ? min(natural, width * 0.45) : natural, alignment: .leading
          )
          .frame(maxHeight: .infinity, alignment: .leading)
          .background(background).overlay(alignment: .trailing) { Theme.border.frame(width: 1) }
        if sticky { content.pinnedBaseColumn().zIndex(1) } else { content }
      }
    }.fixedSize(horizontal: false, vertical: true)
      .overlay(alignment: .bottom) { Theme.border.frame(height: 1) }
  }

  private func list(
    _ snapshot: BaseViewSnapshot, items: [BaseListItem], markers: BaseMarkers, indent: Bool,
    separator: String
  ) -> some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        ForEach(items, id: \.self) { item in
          switch item {
          case .header(let i): group(snapshot.groups[Int(i)])
          case .summary(let i):
            summary(i.map { snapshot.groups[Int($0)].summaries } ?? snapshot.summaries)
          case .row(let index, let ordinal):
            let row = snapshot.rows[Int(index)]
            let title = titleIndex(snapshot)
            let details = snapshot.columns.indices.filter { $0 != title }
            VStack(alignment: .leading, spacing: 0) {
              HStack(alignment: .firstTextBaseline, spacing: 6) {
                if markers == .numbers { Text("\(ordinal + 1).").foregroundStyle(Theme.muted) }
                if markers == .bullets { Text("•").foregroundStyle(Theme.muted) }
                name(row, text: title.map { row.cells[$0].display } ?? row.name)
              }
              TodoWrap(spacing: 4) {
                ForEach(details, id: \.self) { i in
                  HStack(spacing: 4) {
                    if i != details.first { Text(separator).foregroundStyle(Theme.muted) }
                    value(snapshot, row: row, index: i, includeLabel: true)
                  }
                }
              }.themeFont(.interface, .subheadline).foregroundStyle(Theme.muted).padding(.leading, indent ? 18 : 0)
            }.padding(.horizontal, 12).padding(.vertical, 4)
            Theme.border.frame(height: 1)
          }
        }
      }
    }
  }

  private func cards(_ snapshot: BaseViewSnapshot) -> some View {
    GeometryReader { geo in
      let count =
        size.isAccessibilitySize
        ? 1
        : horizontalSize == .regular
          ? max(1, Int((geo.size.width - 16) / 256))
          : max(1, min(2, Int((geo.size.width - 16) / 166)))
      ScrollView {
        if !snapshot.summaries.isEmpty { summary(snapshot.summaries) }
        LazyVGrid(
          columns: Array(
            repeating: GridItem(.flexible(), spacing: 16, alignment: .top), count: count),
          spacing: 16
        ) {
          ForEach(snapshot.rows, id: \.path) { row in
            let layout =
              size.isAccessibilitySize
              ? AnyLayout(HStackLayout(alignment: .top, spacing: 10))
              : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
            let title = row.card?.name ?? ""
            let card = layout {
              if let cover = row.card?.cover {
                BaseCover(service: model.service, path: cover)
                  .aspectRatio(1.5, contentMode: .fit)
                  .frame(width: size.isAccessibilitySize ? 64 : nil)
              }
              VStack(alignment: .leading, spacing: 3) {
                Text(title.isEmpty ? row.name : title).fontWeight(.semibold)
                if let field = row.card?.fields.first {
                  Text(row.cells[Int(field)].display).foregroundStyle(Theme.muted).lineLimit(1)
                }
              }.padding(8).frame(maxWidth: .infinity, alignment: .leading)
            }.background(Theme.panel, in: RoundedRectangle(cornerRadius: 6))
              .clipShape(RoundedRectangle(cornerRadius: 6))
            interactive(card, row: row) { open(row) }
          }
        }.padding(16)
      }
    }
  }
}

extension View {
  fileprivate func pinnedBaseColumn() -> some View {
    visualEffect { view, geometry in
      view.offset(x: max(0, -geometry.frame(in: .scrollView(axis: .horizontal)).minX))
    }
  }
}

struct BaseCover: View {
  let service: VaultService?
  let path: String
  @State private var bitmap: UIImage?
  var body: some View {
    Color.clear.overlay {
      if let url = URL(string: path), ["https", "http"].contains(url.scheme?.lowercased() ?? "") {
        AsyncImage(url: url) { image in
          image.resizable().scaledToFill()
        } placeholder: {
          Theme.mutedSurface
        }
      } else if let bitmap {
        Image(uiImage: bitmap).resizable().scaledToFill()
      }
    }.clipped().accessibilityHidden(true).task(id: path) {
      if !path.hasPrefix("https://"), !path.hasPrefix("http://") {
        bitmap = await service?.cover(path)
      }
    }
  }
}
