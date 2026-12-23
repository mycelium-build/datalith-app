import SwiftUI

struct BaseReader: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @Environment(\.openURL) private var openURL
  @ScaledMetric private var unit = Tokens.rowIos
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
      Heading(AttributedString(file.title))
        .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
        .padding(.horizontal, Tokens.space4)
      if let current = selected ?? views.first?.name {
        Menu {
          ForEach(views.indices, id: \.self) { i in
            let view = views[i]
            Button {
              selected = view.name
            } label: {
              Label {
                Text(view.name)
              } icon: {
                Pixel(view.name == current ? "check" : view.kind == .graph ? "graph" : "base").image
              }
            }.accessibilityAddTraits(view.name == current ? .isSelected : [])
          }
          if !vault.readOnly {
            Divider()
            Button {
              name = (file.path as NSString).lastPathComponent
              rename = true
            } label: {
              commandLabel(.rename, "pen")
            }
          }
        } label: {
          HStack {
            Text(current).bold()
            Pixel("chevron-down", Tokens.iconSm)
          }
          .frame(minHeight: Tokens.rowIos)
        }.disabled(vault.cell != nil).padding(.horizontal, Tokens.space4)
          .accessibilityHint(text(key: .views))
      }
      if let backup = vault.pendingCell {
        VStack(alignment: .leading) {
          Text(backup.path + " · " + backup.label)
          Text(backup.text).lineLimit(2).textSelection(.enabled)
          Button(text(key: .keepCopy)) { vault.keepCellCopy(open: true) }
        }.padding(Tokens.space2).background(.regularMaterial)
      }
      if let failure {
        ScrollView { Text(failure).textSelection(.enabled).padding(Tokens.space4) }
      } else if let pages {
        let info = pages.info
        if info.omitted > 0 {
          Text(showingText(shown: UInt64(info.count), total: info.total))
            .font(.caption).padding(.horizontal, Tokens.space4)
        }
        if info.count == 0 {
          Text(text(key: .noMatchingFiles)).padding(Tokens.space4)
        } else {
          rows(pages, table: views[Int(info.selected)].kind == .table)
            .id(selected)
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
    .onAppear { vault.restoreCell() }
    .onDisappear { if vault.cell == nil { request?.cancel() } }
  }

  private struct Query: Equatable {
    let input: NoteRequest
    let name: String?
    let failed: Bool
  }

  private func load(_ input: NoteRequest) async {
    if let cell = vault.cell {
      if pages == nil, let info = cell.request.info() {
        request = cell.request
        views = cell.request.views()
        selected = views[Int(info.selected)].name
        pages = BasePages(cell.request, info: info)
      }
      return
    }
    request?.cancel()
    pages = nil
    failure = nil
    skeleton = false
    guard let index = input.index else {
      if vault.indexState == .error { failure = text(key: .noCatalog) }
      return
    }
    let next = index.baseView(source: input.source, selectedName: selected)
    request = next
    let threshold = ContinuousClock.now + .milliseconds(300)
    while next.state() == .loading && !Task.isCancelled {
      if ContinuousClock.now >= threshold { skeleton = true }
      try? await Task.sleep(for: .milliseconds(20))
    }
    guard !Task.isCancelled, next.state() != .cancelled else {
      next.cancel()
      return
    }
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

  private func width(_ column: BaseColumn) -> CGFloat {
    unit * (column.source == "file.name" ? 4 : 2.75)
  }

  private func rows(_ pages: BasePages, table: Bool) -> some View {
    let info = pages.info
    return ScrollView(table ? [.horizontal, .vertical] : .vertical) {
      LazyVStack(alignment: .leading, spacing: 0) {
        if table {
          HStack(spacing: 0) {
            ForEach(info.columns.indices, id: \.self) { i in
              Text(info.columns[i].label).font(.caption).foregroundStyle(.secondary)
                .padding(Tokens.space2)
                .frame(width: width(info.columns[i]), alignment: .leading)
            }
          }
          Divider()
        }
        if pages.groups.isEmpty {
          records(pages, table: table, start: 0, count: info.count)
        } else {
          ForEach(pages.groups.indices, id: \.self) { i in
            let group = pages.groups[i]
            HStack(alignment: .firstTextBaseline) {
              Text(group.label).font(.headline)
              Text(group.count.formatted()).font(.caption).foregroundStyle(.secondary)
            }.padding(Tokens.space2).frame(maxWidth: .infinity, alignment: .leading)
              .background(Color(rgba: colors.surfaceSunken))
            records(pages, table: table, start: group.offset, count: group.count)
            summary(group.summaries)
          }
        }
        summary(info.summaries)
      }
    }.scrollEdgeEffectStyle(.hard, for: .vertical)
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

  private func records(_ pages: BasePages, table: Bool, start: UInt32, count: UInt32) -> some View {
    ForEach(Int(start)..<Int(start + count), id: \.self) { index in
      if let row = pages.row(UInt32(index)) {
        let info = pages.info
        VStack(spacing: 0) {
          HStack(alignment: .top, spacing: table ? 0 : Tokens.space2) {
            if !table, info.markers != "none" {
              Text(info.markers == "numbers" ? String(index + 1) + "." : "•")
                .padding(.vertical, Tokens.space3)
            }
            let layout =
              !table && info.indentProperties
              ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
              : AnyLayout(HStackLayout(spacing: 0))
            layout {
              ForEach(row.cells.indices, id: \.self) { i in
                let column = info.columns[i]
                let title = column.source == "file.name"
                cellView(pages, row: row, column: i, title: title)
                  .font(title ? .body.bold() : table ? .body : .callout)
                  .padding(.horizontal, Tokens.space2)
                  .frame(width: table ? width(column) : nil, alignment: .leading)
                  .frame(
                    maxWidth: table ? nil : .infinity, minHeight: Tokens.rowIos, alignment: .leading
                  )
                  .overlay(alignment: .trailing) { if table { Divider() } }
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
    .onChange(of: vault.busy) { if !vault.busy { focused = true } }
  }
}
