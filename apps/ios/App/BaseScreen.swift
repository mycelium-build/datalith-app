import SwiftUI

struct BaseScreen: View {
  let entry: Entry
  let source: String
  let folder: OpenFolder
  let layout: PanelLayout
  let tabletToolbar: NoteToolbar?
  let top: CGFloat
  let opened: Set<String>
  let hideBars: (Bool) -> Void
  let open: (String) -> Void
  let changed: (FileChange.Result) -> Void
  @State private var data: BaseSnapshot?
  @State private var viewName: String?
  @State private var options = BaseOptions()
  @State private var selected: BaseSelection?
  @State private var issue: String?
  @State private var failure: String?
  @State private var filtering = false
  @State private var yaml = false
  @State private var finding = false
  @State private var saving = false
  @State private var fit = 0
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
        .padding(.bottom, layout.insets.bottom)
      } else {
        rows(proxy.size.width)
      }
    }
    .foregroundStyle(Colors.text)
    .toolbar {
      tools
      if let tabletToolbar { tabletToolbar }
    }
    .task(id: Request(source: source, name: viewName, revision: folder.revision)) { await load() }
    .sheet(isPresented: $filtering) {
      if let data { BaseFilterSheet(data: data, options: $options) }
    }
    .fullScreenCover(isPresented: $yaml) {
      BaseYAML(entry: entry, original: source, save: write)
        .disabled(saving)
        .alert("Could Not Save", isPresented: errorAlert) {} message: { Text(failure ?? "") }
    }
    .alert("Base", isPresented: yaml ? .constant(false) : errorAlert) {} message: { Text(failure ?? "") }
  }

  private func rows(_ width: CGFloat) -> some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.fib13) {
        if finding {
          FindInView(query: $options.query) { finding = false }.padding(.horizontal, Tokens.marginIos)
        }
        header(data)
        if let data {
          BaseRows(data: data, options: $options, selected: selected, select: { selected = $0 }, open: open,
            create: { write(.create(data.request, $0)) }, move: { write(.move(data.request, $0, $1)) },
            writable: !folder.readOnly, width: width)
          if data.info.omitted > 0 {
            Text("\(data.info.omitted) rows omitted").textStyle(.caption).padding(.horizontal, Tokens.marginIos)
          }
        } else if let issue {
          Text(issue).foregroundStyle(Colors.danger).padding(.horizontal, Tokens.marginIos)
          if !folder.readOnly { Button("Edit the YAML File") { yaml = true }.padding(.horizontal, Tokens.marginIos) }
        } else { ProgressView().frame(maxWidth: .infinity) }
      }
      .padding(.bottom, layout.insets.bottom + Tokens.fib13)
    }
    .contentMargins(.top, top, for: .scrollContent)
    .modifier(DocumentScroll(phone: layout.phone, hideBars: hideBars) { finding = true })
    .safeAreaInset(edge: .bottom) {
      if let data, let selected {
        BaseCellField(data: data, key: selected, vault: folder.vault, cancel: { self.selected = nil }, save: write)
          .id(selected.row.path + "/" + String(selected.column))
          .disabled(saving)
          .padding(.bottom, layout.insets.bottom)
      }
    }
  }

  private func header(_ snapshot: BaseSnapshot?) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib13) {
      FileTitle(entry: entry)
      if let snapshot {
        Menu {
          ForEach(snapshot.views, id: \.name) { view in
            Button {
              guard view.name != snapshot.view.name else { return }
              options = BaseOptions()
              selected = nil
              findingNode = false
              finding = false
              viewName = view.name
            } label: { Label { Text(view.name) } icon: { view.kind.icon.image() } }
          }
        } label: {
          HStack(spacing: Tokens.fib8) {
            PixelIcon(snapshot.view.kind.icon, size: Tokens.iconSm)
            Text(snapshot.view.name).textStyle(.ui)
            PixelIcon(.chevronDown, size: Tokens.iconSm)
          }
          .frame(minHeight: Tokens.rowIos)
          .foregroundStyle(Colors.textMuted)
        }
      }
    }.padding(.horizontal, Tokens.marginIos)
  }

  @ToolbarContentBuilder private var tools: some ToolbarContent {
    if let data {
      ToolbarItemGroup(placement: layout.column ? .topBarLeading : .topBarTrailing) {
        if data.graph != nil {
          Button { fit += 1 } label: { PixelIcon(.fit) }.accessibilityLabel("Fit")
        }
        BaseMenu(data: data, options: $options, filter: { filtering = true }, find: { findingNode = true },
          yaml: { yaml = true }, writable: !folder.readOnly)
      }
    }
  }

  private struct Request: Equatable {
    let source: String
    let name: String?
    let revision: UUID
  }

  private func load() async {
    issue = nil
    let request = folder.catalog.graphView(source: source, selectedName: viewName)
    while request.state() == .loading && !Task.isCancelled {
      try? await Task.sleep(for: .milliseconds(35))
    }
    if Task.isCancelled { request.cancel(); return }
    let result = await Task.detached { BaseSnapshot(request) }.value
    if Task.isCancelled { request.cancel(); return }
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
    Task {
      defer { saving = false }
      do {
        let result = try await Task.detached { [folder, opened] in
          try change.apply(folder, opened: opened)
        }.value
        if case .definition = change { viewName = nil; options = BaseOptions(); yaml = false }
        selected = nil
        changed(result)
        failure = result.warning
      } catch {
        failure = (error as? VaultError)?.message ?? error.localizedDescription
      }
    }
  }
}
