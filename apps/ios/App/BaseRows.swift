import SwiftUI

struct BaseSelection: Equatable {
  let row: BaseRecord
  let column: Int

  static func == (lhs: Self, rhs: Self) -> Bool {
    lhs.row.path == rhs.row.path && lhs.column == rhs.column
  }
}

struct BaseRows: View {
  let data: BaseSnapshot
  @Binding var options: BaseOptions
  let selected: BaseSelection?
  let select: (BaseSelection) -> Void
  let endEditing: () -> Void
  let open: (String) -> Void
  let create: (UInt32) -> Void
  let move: (BaseRecord, UInt32) -> Void
  let writable: Bool
  let width: CGFloat

  private var columns: [Int] {
    let order = data.info.columns.indices
    guard !order.isEmpty else { return [] }
    return [data.first] + order.filter { $0 != data.first && !options.hidden.contains($0) }
  }

  var body: some View {
    let sections = data.sections(options)
    switch data.view.kind {
    case .table: table(sections)
    case .list, .cards:
      LazyVStack(alignment: .leading, spacing: Tokens.fib13) {
        ForEach(sections) { section in
          group(section)
          if !options.collapsed.contains(section.id) { collection(section.rows) }
        }
      }
    case .kanban: board(sections)
    case .graph: EmptyView()
    }
  }

  private func table(_ sections: [BaseSection]) -> some View {
    ScrollView(.horizontal) {
      LazyVStack(spacing: 0) {
        line(nil).zIndex(2)
          .visualEffect { view, proxy in
            view.offset(y: max(0, -proxy.frame(in: .scrollView(axis: .vertical)).minY))
          }
        ForEach(sections) { section in
          group(section).frame(width: width, alignment: .leading)
            .visualEffect { view, proxy in
              view.offset(x: -proxy.frame(in: .scrollView(axis: .horizontal)).minX)
            }.frame(maxWidth: .infinity, alignment: .leading)
            .background(Colors.surfaceControl)
          if !options.collapsed.contains(section.id) {
            ForEach(section.rows, id: \.path) { row in line(row) }
          }
        }
      }
      .id(ObjectIdentifier(data.request))
      .frame(minWidth: width, alignment: .leading)
    }
    .onScrollPhaseChange { _, phase in
      if phase == .interacting { endEditing() }
    }
  }

  private func line(_ row: BaseRecord?) -> some View {
    HStack(spacing: 0) {
      ForEach(columns, id: \.self) { column in
        let first = column == data.first
        Group {
          if let row {
            value(row, column)
          } else {
            Text(data.info.columns[column].label).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          }
        }
        .lineLimit(2)
        .padding(.leading, first ? Tokens.marginIos : Tokens.fib8)
        .padding(.trailing, Tokens.fib8)
        .frame(width: first ? 151 : 132, height: row == nil ? 46 : rowHeight, alignment: .leading)
        .background(Colors.surface)
        .overlay(alignment: .trailing) { if first { Colors.hairline.frame(width: Tokens.borderWidth) } }
        .visualEffect { view, proxy in
          view.offset(x: first ? -proxy.frame(in: .scrollView(axis: .horizontal)).minX : 0)
        }
        .zIndex(first ? 1 : 0)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(Colors.surface)
    .overlay(alignment: .bottom) { Colors.hairline.frame(height: Tokens.borderWidth) }
  }

  private var rowHeight: CGFloat {
    switch data.info.rowHeight {
    case "tall": 76
    case "extra tall": 96
    case "medium": 56
    default: Tokens.rowIos
    }
  }

  private func value(_ row: BaseRecord, _ column: Int) -> some View {
    let cell = row.cells[column]
    let key = BaseSelection(row: row, column: column)
    return Button {
      if column == data.first { open(row.path) }
      else if writable && cell.editable { select(key) }
      else { open(cell.links.first?.destination.path ?? row.path) }
    } label: {
      Text(cell.text.isEmpty ? "–" : cell.text)
        .textStyle(column == data.first ? .ui : .uiSecondary)
        .foregroundStyle(column == data.first ? Colors.text : Colors.textMuted)
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
        .contentShape(Rectangle())
        .overlay { if selected == key { Rectangle().strokeBorder(Colors.accent, lineWidth: Tokens.focusWidth) } }
    }.buttonStyle(.plain)
  }

  @ViewBuilder private func group(_ section: BaseSection) -> some View {
    let collapsed = options.collapsed.contains(section.id)
    if section.name != nil || !section.stats.isEmpty {
      VStack(alignment: .leading, spacing: Tokens.fib5) {
        if section.name != nil {
          Button {
            if !options.collapsed.insert(section.id).inserted { options.collapsed.remove(section.id) }
          } label: {
            HStack {
              PixelIcon(collapsed ? .chevronRight : .chevronDown, size: Tokens.iconSm)
              Text(section.title).textStyle(.uiStrong)
              Text(section.rows.count.formatted()).textStyle(.caption)
                .padding(.horizontal, Tokens.fib8).background(Colors.hairline)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
          }
        }
        if !collapsed && !section.stats.isEmpty {
          LazyVGrid(columns: [GridItem(.adaptive(minimum: 136), alignment: .leading)], alignment: .leading) {
            ForEach(section.stats.indices, id: \.self) { index in
              let stat = section.stats[index]
              HStack(spacing: Tokens.fib5) {
                Text(stat.title.localizedCaseInsensitiveContains("sum") ? "Σ" : "x̄")
                  .accessibilityLabel(stat.title)
                Text(stat.label)
                Text(stat.text).foregroundStyle(Colors.text)
              }.textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
            }
          }
        }
      }
      .padding(.horizontal, Tokens.marginIos).padding(.vertical, Tokens.fib13)
      .background(Colors.surfaceControl)
    }
  }

  @ViewBuilder private func collection(_ rows: [BaseRecord]) -> some View {
    if data.view.kind == .cards {
      LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Tokens.fib13, alignment: .top), count: 2),
        spacing: Tokens.fib13) {
        ForEach(rows, id: \.path) { card($0) }
      }.padding(.horizontal, Tokens.marginIos)
    } else {
      ForEach(rows.enumerated(), id: \.element.path) { index, row in
        HStack(alignment: .top, spacing: Tokens.fib13) {
          Text(data.info.markers == "bullets" ? "•" : "\(index + 1).").foregroundStyle(Colors.textMuted)
          VStack(alignment: .leading, spacing: 0) {
            Button { open(row.path) } label: { Text(name(row)).textStyle(.uiStrong) }
            Grid(alignment: .leading, horizontalSpacing: Tokens.fib13, verticalSpacing: 0) {
              ForEach(columns.dropFirst(), id: \.self) { column in
                GridRow {
                  Text(data.info.columns[column].label).foregroundStyle(Colors.textMuted)
                  value(row, column)
                }
              }
            }.textStyle(.uiSecondary)
          }
        }
        .padding(.horizontal, Tokens.marginIos)
        Divider().padding(.horizontal, Tokens.marginIos)
      }
    }
  }

  private func name(_ row: BaseRecord) -> String {
    guard !columns.isEmpty else { return row.path }
    return row.cells[data.first].text
  }

  private func card(_ row: BaseRecord) -> some View {
    Button { open(row.path) } label: {
      VStack(alignment: .leading, spacing: 0) {
        if data.cards?.imageProperty != nil {
          CardCover(path: row.image?.path, contain: data.cards?.contain == true)
            .aspectRatio(CGFloat(max(0.25, data.cards?.aspectRatio ?? 1.5)), contentMode: .fit)
        }
        VStack(alignment: .leading, spacing: Tokens.fib5) {
          Text(name(row)).textStyle(.uiStrong)
          ForEach(columns.dropFirst(), id: \.self) { column in
            Text(row.cells[column].text).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          }
        }.frame(maxWidth: .infinity, alignment: .leading).padding(Tokens.fib13)
      }
      .multilineTextAlignment(.leading)
      .background(data.view.kind == .kanban ? Colors.surface : Colors.surfaceSunken)
      .overlay(Rectangle().strokeBorder(Colors.hairline, lineWidth: Tokens.borderWidth))
    }.buttonStyle(.plain)
  }

  private func board(_ sections: [BaseSection]) -> some View {
    ScrollView(.horizontal) {
      HStack(alignment: .top, spacing: Tokens.fib13) {
        ForEach(sections) { section in
          VStack(alignment: .leading, spacing: Tokens.fib8) {
            HStack {
              Text(section.title).textStyle(.uiStrong)
              Text(section.rows.count.formatted()).foregroundStyle(Colors.textMuted)
            }.padding(.vertical, Tokens.fib8)
            ForEach(section.rows, id: \.path) { row in
              card(row).contextMenu { destinations(row, sections) }
            }
            if writable, let column = section.board, let target = data.request.boardColumn(column: column) {
              if let reason = target.createReason {
                Text(reason).textStyle(.caption).foregroundStyle(Colors.textMuted)
              } else {
                Button { create(column) } label: { Label { Text("New") } icon: { PixelIcon(.plus) } }
                  .frame(minHeight: Tokens.rowIos)
              }
            }
          }
          .padding(Tokens.fib8).frame(width: 281, alignment: .leading)
          .background(Colors.surfaceSunken)
        }
      }.padding(.horizontal, Tokens.marginIos)
    }
  }

  @ViewBuilder private func destinations(_ row: BaseRecord, _ sections: [BaseSection]) -> some View {
    if writable {
      ForEach(sections) { section in
        if let column = section.board, data.request.moveCardError(row: row.index, column: column) == nil {
          Button("Move to \(section.title)") { move(row, column) }
        }
      }
    }
  }
}

private struct CardCover: View {
  let path: String?
  let contain: Bool
  @Environment(\.noteProvider) private var provider
  @State private var bitmap: UIImage?

  var body: some View {
    Colors.hairline.overlay {
      if let bitmap { Image(uiImage: bitmap).resizable().aspectRatio(contentMode: contain ? .fit : .fill) }
    }.clipped()
    .task(id: path) {
      bitmap = nil
      guard let path else { return }
      let data = await Task.detached { [provider] in try? provider?.read(path: path) }.value
      if let data, !Task.isCancelled { bitmap = UIImage(data: data) }
    }
  }
}
