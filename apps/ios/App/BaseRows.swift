import SwiftUI

struct BaseRows: View {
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

  var columns: [Int] {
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
    switch data.view.kind {
    case .list, .cards:
      LazyVStack(alignment: .leading, spacing: Tokens.fib13) {
        ForEach(sections) { section in
          group(section)
          if !options.collapsed.contains(section.id) { collection(section.rows) }
        }
      }
    case .kanban:
      KanbanBoard(sections: sections, place: place, request: data.request, width: width, bottomInset: bottomInset, wide: wide,
        destinations: destinations(sections),
        writable: writable, moving: moving, card: cardBody, open: open, create: create, move: move)
    case .graph, .table: EmptyView()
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

  @ViewBuilder func group(_ section: BaseSection) -> some View {
    let collapsed = options.collapsed.contains(section.id)
    if section.name != nil || !section.stats.isEmpty {
      HStack(spacing: Tokens.fib8) {
        if section.name != nil {
          Button {
            if !options.collapsed.insert(section.id).inserted { options.collapsed.remove(section.id) }
          } label: {
            HStack(spacing: Tokens.fib8) {
              PixelIcon(collapsed ? .chevronRight : .chevronDown, size: Tokens.iconSm)
              Text(section.title).textStyle(.uiStrong)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
          }
        }
        if !collapsed && !section.stats.isEmpty {
          if section.name == nil { Spacer(minLength: 0) }
          SummaryButton(stats: section.stats).id(section.id)
        }
      }
      .padding(.horizontal, Tokens.marginIos)
      .padding(.vertical, !collapsed && !section.stats.isEmpty ? Tokens.fib2 : Tokens.fib13)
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
        CardCover(source: row.image, contain: data.cards?.contain == true, canPreview: data.view.kind == .cards)
          .id(row.image)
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
  let source: Destination?
  let contain: Bool
  let canPreview: Bool
  @Environment(\.imagePreview) private var preview

  var body: some View {
    LoadedImage(source: source) { bitmap, _ in
      Colors.hairline.overlay {
        if let bitmap { Image(uiImage: bitmap).resizable().aspectRatio(contentMode: contain ? .fit : .fill) }
      }.clipped()
      .overlay {
        if canPreview, let bitmap, let path = source?.url(target: nil)?.lastPathComponent {
          GeometryReader { proxy in
            let show = {
              Feedback.lift()
              preview.wrappedValue = ImagePreview(bitmap: bitmap, filename: path,
                source: proxy.frame(in: .global))
            }
            Color.clear.contentShape(Rectangle())
              .onLongPressGesture(perform: show)
              .accessibilityAction(named: "View Cover", show)
          }
        }
      }
    }
  }
}

private struct SummaryButton: View {
  let stats: [BaseSummary]
  @State private var showing = false

  var body: some View {
    Button { showing = true } label: {
      HStack(spacing: Tokens.fib5) {
        Text("Σ").fontWeight(.semibold)
        Text("Summary")
      }
      .textStyle(.uiSecondary)
      .foregroundStyle(Colors.textMuted)
      .padding(.horizontal, Tokens.fib8).padding(.vertical, Tokens.fib5)
      .background(Colors.hairline, in: .capsule)
      .fixedSize()
      .frame(minHeight: Tokens.rowIos)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .popover(isPresented: $showing) {
      ScrollView {
        VStack(spacing: Tokens.fib8) {
          ForEach(stats.indices, id: \.self) { index in
            if index != 0 { Divider() }
            row(stats[index])
          }
        }
        .padding(Tokens.fib13)
      }
      .scrollBounceBehavior(.basedOnSize)
      .frame(idealWidth: 310, idealHeight: min(420, CGFloat(stats.count) * 55 + Tokens.fib13), maxHeight: 420)
      .presentationCompactAdaptation(.popover)
    }
  }

  private func row(_ stat: BaseSummary) -> some View {
    HStack(spacing: Tokens.fib8) {
      Group {
        if let symbol = stat.symbol { Text(symbol) }
        else { Image(systemName: stat.operationIcon) }
      }
      .font(.caption.weight(.medium))
      .foregroundStyle(Colors.textMuted)
      .frame(width: 20, height: 20)
      .background(Colors.hairline, in: .rect(cornerRadius: 6))
      VStack(alignment: .leading, spacing: Tokens.fib2) {
        Text(stat.label).textStyle(.uiSecondary).foregroundStyle(Colors.text)
        Text(stat.title).textStyle(.caption).foregroundStyle(Colors.textMuted)
      }
      Spacer(minLength: 0)
      Text(stat.summaryValue).textStyle(.uiStrong).monospacedDigit()
        .multilineTextAlignment(.trailing).layoutPriority(1)
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("\(stat.label), \(stat.title), \(stat.text)")
  }
}

extension BaseSummary {
  var symbol: String? {
    switch title {
    case "Sum": "Σ"
    case "Average", "roundedAverage": "x̄"
    case "Median": "x̃"
    case "Range": "Δ"
    case "Stddev": "σ"
    default: nil
    }
  }

  var operationIcon: String {
    switch title {
    case "Min": "arrow.down.to.line"
    case "Max": "arrow.up.to.line"
    case "Latest", "Earliest", "DateRange": "calendar"
    case "Filled": "square.fill"
    case "Empty", "Unchecked": "square"
    case "Checked": "checkmark.square"
    case "Unique": "square.on.square"
    default: "function"
    }
  }

  var summaryValue: String {
    let iso = #/(\d{4}-\d{2}-\d{2})(?:[T ]((?:[01]\d|2[0-3]):[0-5]\d)(?::[0-5]\d(?:\.\d+)?)?(?:Z|[+-]\d{2}:\d{2})?)?/#
    guard let match = text.wholeMatch(of: iso),
      let day = TaskDate.parse(String(match.1)), TaskDate.stamp(day) == match.1 else { return text }
    let short = day.formatted(.dateTime.locale(Locale(identifier: "en_GB")).day().month(.abbreviated))
    return short + (match.2.map { " · " + $0 } ?? "")
  }
}
