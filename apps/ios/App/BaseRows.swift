import SwiftUI

struct BaseRows: View {
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.imagePreview) private var preview
  let data: BaseSnapshot
  let place: BasePlace
  @Binding var options: BaseOptions
  let edit: BaseCellEdit?
  let vault: MobileVault
  let select: (BaseSelection) -> Void
  let endEditing: () -> Void
  let open: (String) -> Void
  let create: (UInt32) -> Void
  let move: (BaseRecord, UInt32) -> Void
  let writable: Bool
  let width: CGFloat
  let bottomInset: CGFloat
  let wide: Bool
  let moving: Bool
  let cellY: (CGFloat) -> Void

  private var columns: [Int] {
    let order = data.info.columns.indices
    guard !order.isEmpty else { return [] }
    return [data.first] + order.filter { $0 != data.first && !options.hidden.contains($0) }
  }

  var body: some View {
    let sections = data.sections(options)
    if sections.allSatisfy({ $0.rows.isEmpty }) {
      Text("No Notes Found").textStyle(.ui).foregroundStyle(Colors.textMuted)
        .padding(.horizontal, Tokens.marginIos)
    }
    if data.view.kind == .kanban || sections.contains(where: { !$0.rows.isEmpty }) {
      content(sections)
    }
  }

  @ViewBuilder private func content(_ sections: [BaseSection]) -> some View {
    let grid = summaryGrid(sections)
    switch data.view.kind {
    case .table: table(sections, grid).clipped()
    case .list, .cards:
      LazyVStack(alignment: .leading, spacing: Tokens.fib13) {
        ForEach(sections) { section in
          group(section, grid)
          if !options.collapsed.contains(section.id) { collection(section.rows) }
        }
      }
    case .kanban:
      KanbanBoard(sections: sections, place: place, request: data.request, width: width, bottomInset: bottomInset, wide: wide,
        destinations: destinations(sections),
        writable: writable, moving: moving, card: cardBody, open: open, create: create, move: move)
    case .graph: EmptyView()
    }
  }

  private func destinations(_ sections: [BaseSection]) -> [UInt32: [UInt32]] {
    guard writable else { return [:] }
    let columns = sections.compactMap(\.board)
    var result: [UInt32: [UInt32]] = [:]
    for section in sections where section.board != nil {
      for row in section.rows {
        result[row.index] = columns.filter {
          $0 != section.board && data.request.moveCardError(row: row.index, column: $0) == nil
        }
      }
    }
    return result
  }

  private func table(_ sections: [BaseSection], _ grid: [GridItem]) -> some View {
    let visible = columns
    return VStack(spacing: 0) {
      line(nil, visible).zIndex(2)
        .visualEffect { view, proxy in
          view.offset(y: max(0, -proxy.frame(in: .scrollView(axis: .vertical)).minY))
        }
      LazyVStack(spacing: 0) {
        ForEach(sections) { section in
          group(section, grid).frame(width: width, alignment: .leading)
            .visualEffect { view, proxy in
              view.offset(x: -proxy.frame(in: .scrollView(axis: .horizontal)).minX)
            }.frame(maxWidth: .infinity, alignment: .leading)
            .background(Colors.surfaceControl)
          if !options.collapsed.contains(section.id) {
            ForEach(section.rows, id: \.path) { row in line(row, visible) }
          }
        }
      }
    }
    .id(visible)
    .id(data.view.name)
    .frame(minWidth: width, alignment: .leading)
  }

  private func line(_ row: BaseRecord?, _ columns: [Int]) -> some View {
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

  @ViewBuilder private func value(_ row: BaseRecord, _ column: Int) -> some View {
    let cell = row.cells[column]
    let key = BaseSelection(row: row, column: column)
    if let edit, edit.key == key {
      BaseCellField(edit: edit, vault: vault, submit: endEditing).id(ObjectIdentifier(edit))
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named("baseRows")).midY } action: { cellY($0) }
    } else {
      Button {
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
      }.buttonStyle(TouchStyle())
    }
  }

  // Every section uses the same columns, even when the widest group is collapsed.
  private func summaryGrid(_ sections: [BaseSection]) -> [GridItem] {
    let font = TypeStyle.uiSecondary.uiFont(at: textSize)
    let bold = TypeStyle.uiSecondary.uiFont(at: textSize, bold: true)
    var minimum: CGFloat = 122
    for section in sections {
      for stat in section.stats {
        let label = "\(stat.symbol) \(stat.label)" as NSString
        let name = label.size(withAttributes: [.font: font]).width
        let value = (stat.text as NSString).size(withAttributes: [.font: bold]).width
        minimum = max(minimum, ceil(name) + Tokens.fib5 + ceil(value))
      }
    }
    let available = width - 2 * Tokens.marginIos - Tokens.iconSm - Tokens.fib8
    return [GridItem(.adaptive(minimum: max(1, min(minimum, available))), spacing: Tokens.fib13, alignment: .leading)]
  }

  @ViewBuilder private func group(_ section: BaseSection, _ grid: [GridItem]) -> some View {
    let collapsed = options.collapsed.contains(section.id)
    if section.name != nil || !section.stats.isEmpty {
      VStack(alignment: .leading, spacing: Tokens.fib5) {
        if section.name != nil {
          Button {
            if !options.collapsed.insert(section.id).inserted { options.collapsed.remove(section.id) }
          } label: {
            HStack(spacing: Tokens.fib8) {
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
          LazyVGrid(columns: grid, alignment: .leading, spacing: Tokens.fib5) {
            ForEach(section.stats, id: \.source) { stat in
              let label = Text("\(stat.symbol) \(stat.label)").foregroundStyle(Colors.textMuted)
              let value = Text(stat.text).fontWeight(.semibold)
              ViewThatFits(in: .horizontal) {
                HStack(spacing: Tokens.fib5) { label; value }
                VStack(alignment: .leading, spacing: 0) { label; value }
              }
              .textStyle(.uiSecondary)
              .accessibilityElement(children: .ignore)
              .accessibilityLabel("\(stat.title) \(stat.label), \(stat.text)")
            }
          }
          .padding(.leading, Tokens.iconSm + Tokens.fib8)
        }
      }
      .padding(.horizontal, Tokens.marginIos).padding(.vertical, Tokens.fib13)
      .background(Colors.surfaceControl)
    }
  }

  @ViewBuilder private func collection(_ rows: [BaseRecord]) -> some View {
    if data.view.kind == .cards {
      LazyVGrid(columns: [GridItem(.adaptive(minimum: wide ? 180 : 150), spacing: Tokens.fib13, alignment: .top)],
        spacing: Tokens.fib13) {
        ForEach(rows, id: \.path) { card($0) }
      }.padding(.horizontal, Tokens.marginIos)
    } else {
      ForEach(rows.enumerated(), id: \.element.path) { index, row in
        Button { open(row.path) } label: {
          HStack(alignment: .top, spacing: Tokens.fib13) {
            if data.info.markers == "bullets" {
              Text("•").foregroundStyle(Colors.textMuted)
            } else {
              Text("\(rows.count).").hidden()
                .overlay(alignment: .trailing) { Text("\(index + 1).") }
                .monospacedDigit()
                .fixedSize()
                .foregroundStyle(Colors.textMuted)
            }
            VStack(alignment: .leading, spacing: Tokens.fib5) {
              Text(name(row)).textStyle(.uiStrong)
              Grid(alignment: .leading, horizontalSpacing: Tokens.fib13, verticalSpacing: Tokens.fib5) {
                ForEach(columns.dropFirst(), id: \.self) { column in
                  GridRow {
                    Text(data.info.columns[column].label).foregroundStyle(Colors.textMuted)
                    let text = row.cells[column].text
                    Text(text.isEmpty ? "–" : text)
                  }
                }
              }.textStyle(.uiSecondary)
            }
          }
          .multilineTextAlignment(.leading)
          .frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
          .padding(.horizontal, Tokens.marginIos)
          .contentShape(Rectangle())
        }.buttonStyle(TouchStyle())
        Divider().padding(.horizontal, Tokens.marginIos)
      }
    }
  }

  private func name(_ row: BaseRecord) -> String {
    guard !columns.isEmpty else { return row.path }
    return row.cells[data.first].text
  }

  private func card(_ row: BaseRecord) -> some View {
    Button {
      if preview.wrappedValue == nil { open(row.path) }
    } label: {
      cardBody(row).contentShape(Rectangle())
    }
    .buttonStyle(TouchStyle(card: true))
  }

  private func cardBody(_ row: BaseRecord) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if data.cards?.imageProperty != nil {
        CardCover(path: row.image?.path, contain: data.cards?.contain == true, canPreview: data.view.kind == .cards)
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
  }
}

private struct CardCover: View {
  let path: String?
  let contain: Bool
  let canPreview: Bool
  @Environment(\.imagePreview) private var preview
  @Environment(\.noteProvider) private var provider
  @State private var bitmap: UIImage?

  var body: some View {
    Colors.hairline.overlay {
      if let bitmap { Image(uiImage: bitmap).resizable().aspectRatio(contentMode: contain ? .fit : .fill) }
    }.clipped()
    .overlay {
      if canPreview, let bitmap, let path {
        GeometryReader { proxy in
          let show = {
            Feedback.lift()
            preview.wrappedValue = ImagePreview(bitmap: bitmap, filename: (path as NSString).lastPathComponent,
              source: proxy.frame(in: .global))
          }
          Color.clear.contentShape(Rectangle())
            .onLongPressGesture(perform: show)
            .accessibilityAction(named: "View Cover", show)
        }
      }
    }
    .task(id: path) {
      bitmap = nil
      guard let path else { return }
      let data = await Task.detached { [provider] in try? provider?.read(path: path) }.value
      if let data, !Task.isCancelled { bitmap = UIImage(data: data) }
    }
  }
}

private extension BaseSummary {
  var symbol: String {
    switch title {
    case "Sum": "Σ"
    case "Average": "x̄"
    case "Min": "min"
    case "Max": "max"
    case "Median": "med"
    case "Stddev": "σ"
    case "Unique": "≠"
    default: title
    }
  }
}
