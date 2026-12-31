import SwiftUI

struct BaseScreen: View {
  @Environment(\.fileCommands) private var commands
  let entry: Entry
  let source: String
  let folder: OpenFolder
  let layout: PanelLayout
  let toolbar: NoteToolbar?
  let top: CGFloat
  let opened: Set<String>
  let place: BasePlace
  let hideBars: (Bool) -> Void
  let cell: BaseCellEdit?
  let setCell: (BaseCellEdit?) -> Void
  let finishCell: (@escaping () -> Void) -> Void
  let open: (String) -> Void
  let changed: (FileChange.Result) -> Void
  @State private var data: BaseSnapshot?
  @State private var issue: String?
  @State private var failure: String?
  @State private var yaml = false
  @State private var conflict = false
  private var storedDraft: FileDraft<StoredText> { FileDraft(folder, entry) }
  @State private var finding = false
  @State private var pull: CGFloat = 0
  @State private var saving = false
  @State private var moving = false
  @State private var fit = 0
  @State private var menu = BaseMenuPresentation()
  @State private var findingNode = false

  var body: some View {
    GeometryReader { proxy in
      if let data, let graph = data.graph {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          header(data)
          BaseGraph(graph: graph, fit: fit, finding: $findingNode, open: open)
            .id(ObjectIdentifier(graph))
        }
        .padding(.top, top)
        .padding(.bottom, graphBottom)
      } else {
        rows(proxy.size, underBar: layout.duoBar ? proxy.safeAreaInsets.bottom : 0)
      }
    }
    .safeAreaInset(edge: .bottom, spacing: 0) { cloudNotice }
    .foregroundStyle(Colors.text)
    .documentTools(layout, toolbar, count: data.map { $0.graph == nil ? 1 : 2 } ?? 0) { tools }
    .task(id: Request(source: source, name: place.name, revision: folder.listingFinished ? folder.revision : nil)) { await load() }
    .onChange(of: place.options.group) { place.settings.wrappedValue.collapsed.removeAll() }
    .onAppear {
      if !folder.readOnly, let saved = storedDraft.read() {
        if saved.text.utf8.elementsEqual(source.utf8) { storedDraft.clear() }
        else { yaml = true }
      }
    }
    .preference(key: FileEditorBusy.self, value: yaml || saving)
    .fullScreenCover(isPresented: $yaml) {
      BaseYAML(entry: entry, original: source, data: data, stored: storedDraft, conflict: $conflict, save: write)
        .onChange(of: source, initial: true) { _, current in
          if !saving, let saved = storedDraft.read(), !saved.original.utf8.elementsEqual(current.utf8) {
            conflict = true
          }
        }
        .disabled(saving)
        .alert("Couldn’t Save", isPresented: errorAlert) {} message: { Text(failure ?? "") }
    }
    .onChange(of: failure) { if failure != nil { Feedback.reject() } }
    .alert("Couldn’t Save Base", isPresented: yaml ? .constant(false) : errorAlert) {} message: { Text(failure ?? "") }
  }

  @ViewBuilder private var cloudNotice: some View {
    if folder.provider.external && folder.searchIncomplete {
      Text("Some files weren’t searched.").textStyle(.uiSecondary)
        .padding(Tokens.fib8).background(Colors.surface)
    }
  }

  private var graphBottom: CGFloat {
    if layout.duoBar { return 0 }
    return findingNode ? layout.inputBottom : layout.insets.bottom
  }

  private var bottom: CGFloat {
    (cell == nil ? layout.insets.bottom : 0) + Tokens.fib13
  }

  private func rows(_ size: CGSize, underBar: CGFloat) -> some View {
    Group {
      if let data, data.view.kind == .table {
        BaseTable(rows: records(data, width: size.width, underBar: underBar),
          title: tableTitle(data, inBar: false), finding: finding, phone: layout.phone, hideBars: hideBars,
          pull: $pull, find: {
            if pull > 110 { finding = true }
            pull = 0
          })
          .id(data.view.name)
          .overlay(alignment: .top) { if pull > 0 { FindPreview(pull: pull) } }
          .padding(.top, top)
          // The heading cell leaves the table while scrolling, so the bar takes its title from here.
          .overlay { FileTitle(entry: entry, inContent: false) }
      } else {
        verticalRows(size, underBar: underBar)
      }
    }
    .safeAreaBar(edge: .bottom, spacing: 0) {
      if let cell {
        BaseCellActions(edit: cell, cancel: { setCell(nil) }, submit: { finishCell {} })
          .id(ObjectIdentifier(cell))
          .padding(.bottom, layout.inputBottom)
      }
    }
  }

  private func records(_ data: BaseSnapshot, width: CGFloat, underBar: CGFloat) -> BaseRows {
    BaseRows(data: data, place: place, options: place.settings, edit: cell, vault: folder.vault, select: { key in
      guard key != cell?.key else { return }
      finishCell { setCell(BaseCellEdit(key, in: data)) }
    }, endEditing: { finishCell {} }, open: open,
      create: { write(.create(data.request, $0)) }, move: { write(.move(data.request, $0, $1)) },
      writable: !folder.readOnly, width: width, bottomInset: bottom + underBar, wide: layout.split, moving: moving)
  }

  private func tableTitle(_ data: BaseSnapshot?, inBar: Bool = true) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib13) {
      if finding {
        FindInView(query: place.settings.query) { finding = false }.padding(.horizontal, Tokens.marginIos)
      }
      header(data, inBar: inBar)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func verticalRows(_ size: CGSize, underBar: CGFloat) -> some View {
    let board = data?.view.kind == .kanban
    return ScrollView {
      VStack(alignment: .leading, spacing: Tokens.fib13) {
        tableTitle(data)
        if let data {
          records(data, width: size.width, underBar: underBar)
          if data.info.omitted > 0 {
            Text("\(data.info.omitted) rows omitted").textStyle(.caption).padding(.horizontal, Tokens.marginIos)
          }
        } else if let issue {
          Text(issue).foregroundStyle(Colors.danger).padding(.horizontal, Tokens.marginIos)
          if !folder.readOnly { Button("Edit the YAML File") { yaml = true }.padding(.horizontal, Tokens.marginIos) }
        } else { ProgressView().frame(maxWidth: .infinity) }
      }
      .padding(.bottom, board ? 0 : bottom)
      // The board scrolls each column independently, all the way behind the bar.
      .frame(height: board ? max(Tokens.rowIos * 5, size.height + underBar - top) : nil, alignment: .top)
    }
    .contentMargins(.top, top, for: .scrollContent)
    .modifier(BaseScroll(view: data?.view.name, offset: place.vertical, remember: place.scrollY))
    .modifier(DocumentScroll(phone: layout.phone, searchTop: !finding ? top : nil, hideBars: { hidden in
      if data != nil { hideBars(hidden) }
    }, onDrag: { finishCell {} }) {
      finding = true
    })
  }

  private func header(_ snapshot: BaseSnapshot?, inBar: Bool = true) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      FileTitle(entry: entry, spacing: 0, inBar: inBar)
      if let snapshot {
        HStack {
          BaseViewMenu(views: snapshot.views, current: snapshot.view, select: selectView)
          if !place.options.filters.isEmpty {
            ScrollView(.horizontal) {
              HStack {
                ForEach(place.options.filters.keys.sorted(), id: \.self) { key in
                  if let value = place.options.filters[key] {
                    Button { finishCell { place.settings.wrappedValue.filters[key] = nil } } label: {
                      HStack {
                        Text(value.isEmpty ? "Empty" : value)
                        PixelIcon(.close, size: Tokens.iconSm)
                      }
                    }.buttonStyle(.glass)
                  }
                }
              }
            }.scrollIndicators(.hidden)
          }
        }
      }
    }.padding(.horizontal, Tokens.marginIos)
  }

  private func selectView(_ name: String) {
    finishCell {
      findingNode = false
      finding = false
      hideBars(false)
      place.select(name)
    }
  }

  @ViewBuilder private var tools: some View {
    if let data {
      if data.graph != nil {
        Button { fit += 1 } label: { PixelIcon(.fit) }.accessibilityLabel("Fit")
      }
      BaseMenu(data: data, options: place.settings, menu: $menu, find: { findingNode = true },
        yaml: { finishCell { yaml = true } }, writable: !folder.readOnly, popover: layout.tablet || layout.split)
        .disabled(cell != nil)
    }
  }

  private struct Request: Equatable {
    let source: String
    let name: String?
    let revision: UUID?
  }

  private func load() async {
    // The core queries a complete catalog. Partial directory batches cannot supply a new graph.
    guard folder.listingFinished else { return }
    issue = nil
    if !place.options.query.isEmpty { finding = true }
    let request = folder.catalog.graphView(source: source, selectedName: place.name)
    while request.state() == .loading && !Task.isCancelled {
      try? await Task.sleep(for: .milliseconds(35))
    }
    if Task.isCancelled { request.cancel(); return }
    let result = await Task.detached { [data] in BaseSnapshot(request, previous: data) }.value
    if Task.isCancelled { request.cancel(); return }
    moving = false
    if let result { place.load(columns: result.info.columns.map(\.source)) }
    data = result
    if let error = request.issue() {
      issue = "Line \(error.line) · \(error.message)"
    } else if result == nil { issue = "This view couldn’t be loaded." }
  }

  private var errorAlert: Binding<Bool> {
    Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
  }

  private func write(_ change: BaseChange) {
    guard !saving, !folder.readOnly else { return }
    saving = true
    if case .move = change { moving = true }
    Task {
      defer { saving = false }
      do {
        let result = try await Task.detached { [folder, opened] in
          try change.apply(folder, opened: opened)
        }.value
        if yaml {
          storedDraft.clear()
          yaml = false
        }
        if case .definition(_, _, let text) = change {
          if validateBase(source: text) != nil { commands?.perform(.notice("Saved with a YAML error.")) }
        }
        changed(result)
        failure = result.warning
      } catch {
        moving = false
        if case .definition = change, error as? VaultError == .Conflict {
          conflict = true
          return
        }
        failure = (error as? VaultError)?.message ?? error.localizedDescription
      }
    }
  }
}
