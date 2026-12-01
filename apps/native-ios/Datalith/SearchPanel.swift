import SwiftUI

struct SearchPanel: View {
  let model: AppModel
  @State private var query = ""
  @State private var hits: [SearchHit] = []
  @State private var selection: String?
  @State private var pending = false
  @State private var indexing = false
  @Environment(\.dynamicTypeSize) private var size

  private var trimmed: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
  private var recents: [TreeNode] {
    model.recentFiles.compactMap { model.filesByPath[$0] }
  }
  private var paths: [String] { trimmed.isEmpty ? recents.map(\.path) : hits.map(\.path) }
  private var hint: String {
    if indexing { return "Indexing…" }
    if trimmed.isEmpty { return "Start typing to search your vault" }
    if trimmed.count < 3 { return "Keep typing to search" }
    return pending ? "Searching…" : "No files match your query"
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        HStack {
          Pixel("search").foregroundStyle(Theme.muted)
          SearchField(query: $query, move: move, close: { model.searching = false }, openSelection: {
            guard let selection, paths.contains(selection) else { return false }
            open(selection)
            return true
          })
          .frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 10))
        }.padding(.horizontal, 12)
          .background(Theme.panel, in: RoundedRectangle(cornerRadius: 9))
        if !size.isAccessibilitySize {
          Button("Cancel") { model.searching = false }
            .fixedSize().frame(minHeight: 44).accessibilityIdentifier("cancelSearch")
        }
      }.padding(.horizontal, 14).padding(.vertical, 8)
      Divider()
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            if trimmed.isEmpty && !recents.isEmpty {
              Text("Recent").themeFont(.headings, .headline).padding(.horizontal, 16).padding(.vertical, 8)
                .accessibilityAddTraits(.isHeader)
              ForEach(recents, id: \.path) { node in
                row(path: node.path, name: node.name, folder: folder(node.path.parentKey), hit: nil)
              }
            } else if hits.isEmpty {
              Text(hint).foregroundStyle(Theme.muted).padding()
            } else {
              ForEach(hits, id: \.path) { hit in
                let ambiguous = model.ambiguousNames.contains(hit.name.lowercased())
                row(path: hit.path, name: hit.name, folder: ambiguous ? folder(hit.folder) : nil, hit: hit)
              }
            }
          }.id(trimmed.isEmpty)
        }
        .onChange(of: selection) { _, path in
          if let path { proxy.scrollTo(path) }
        }
      }
    }
    .task(id: SearchRequest(query: trimmed, revision: model.catalogRevision)) {
      hits = []
      selection = nil
      guard let service = model.service else { return }
      let request = trimmed
      pending = request.count >= 3
      // The catalog publishes its last file event just before marking the index ready.
      while !Task.isCancelled {
        let building = await service.isIndexing()
        guard !Task.isCancelled else { return }
        indexing = building
        if !building { break }
        do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
      }
      guard request.count >= 3 else { return }
      do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
      let found = await service.search(request)
      guard !Task.isCancelled else { return }
      hits = found
      pending = false
    }
  }

  private struct SearchRequest: Equatable {
    let query: String
    let revision: Int
  }

  private func folder(_ path: String) -> String { path.isEmpty ? "/" : path + "/" }

  private func open(_ path: String) { Task { await model.navigate(path, via: .replace) } }

  private func move(_ step: Int) {
    let files = paths
    guard !files.isEmpty else { return }
    let previous = selection.flatMap { files.firstIndex(of: $0) } ?? (step > 0 ? -1 : files.count)
    selection = files[min(max(previous + step, 0), files.count - 1)]
  }

  private func row(path: String, name: String, folder: String?, hit: SearchHit?) -> some View {
    Button { if !model.rowTouchMoved { open(path) } } label: {
      HStack(alignment: .top, spacing: 8) {
        Pixel(model.filesByPath[path]?.icon ?? "file").foregroundStyle(Theme.ink)
        VStack(alignment: .leading, spacing: 4) {
          let layout = size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6))
          layout {
            Text(name).fontWeight(.semibold)
            if let folder { Text(folder).themeFont(.interface, .caption1).lineLimit(1).foregroundStyle(Theme.muted) }
            if let hit {
              if !size.isAccessibilitySize { Spacer(minLength: 0) }
              badge(hit)
            }
          }
          if let hit, !hit.snippet.isEmpty {
            Text(snippet(hit)).themeFont(.interface, .subheadline).foregroundStyle(Theme.muted)
              .lineLimit(1).truncationMode(.tail)
          }
        }
      }.multilineTextAlignment(.leading).padding(.horizontal, 16).padding(.vertical, 6)
        .frame(maxWidth: .infinity, minHeight: hit == nil ? 44 : 56, alignment: .leading)
        .background(selection == path ? Theme.mutedSurface : .clear).contentShape(Rectangle())
    }.buttonStyle(.plain).hoverEffect(.highlight)
      .accessibilityAddTraits(selection == path ? .isSelected : [])
      .accessibilityIdentifier((hit == nil ? "recent." : "result.") + path).id(path)
  }

  private func badge(_ hit: SearchHit) -> some View {
    let best = hits.first?.score ?? 0
    let ratio = best > 0 ? hit.score / best : 0
    let color = Color(uiColor: ratio >= 0.66 ? Theme.success : ratio >= 0.33 ? Theme.warning : Theme.info)
    return Text(verbatim: String(format: "%.2f", hit.score))
      .themeFont(.interface, .caption1).monospacedDigit().foregroundStyle(color).fixedSize()
      .padding(.horizontal, 5).padding(.vertical, 2)
      .background(color.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
  }

  private func snippet(_ hit: SearchHit) -> AttributedString {
    var result = AttributedString(hit.snippet)
    for highlight in hit.highlights {
      let ns = NSRange(location: Int(highlight.location), length: Int(highlight.length))
      if let range = Range(ns, in: hit.snippet), let indices = Range(range, in: result) {
        result[indices].backgroundColor = Color(uiColor: Theme.warning).opacity(0.3)
        result[indices].inlinePresentationIntent = .stronglyEmphasized
      }
    }
    return result
  }
}

private struct SearchField: UIViewRepresentable {
  @Binding var query: String
  let move: (Int) -> Void
  let close: () -> Void
  let openSelection: () -> Bool

  final class Field: UITextField, UITextFieldDelegate, DocumentShortcutSource {
    var update: (String) -> Void = { _ in }
    var moveSelection: (Int) -> Void = { _ in }
    var closeSearch: () -> Void = {}
    var openSelection: () -> Bool = { false }
    override func didMoveToWindow() {
      super.didMoveToWindow()
      if window != nil { DispatchQueue.main.async { [weak self] in self?.becomeFirstResponder() } }
    }
    override var keyCommands: [UIKeyCommand]? {
      [(UIKeyCommand.inputUpArrow, #selector(up), "Previous result"), (UIKeyCommand.inputDownArrow, #selector(down), "Next result"),
       (UIKeyCommand.inputEscape, #selector(escape), "Close search"), ("\r", #selector(enter), "Open result")].map { input, action, title in
        let key = UIKeyCommand(input: input, modifierFlags: [], action: action)
        key.discoverabilityTitle = title
        key.wantsPriorityOverSystemBehavior = true
        return key
      }
    }
    @objc func up() { moveSelection(-1) }
    @objc func down() { moveSelection(1) }
    @objc func escape() { closeSearch() }
    @objc func enter() {
      if !openSelection() { resignFirstResponder() }
    }
    @objc func changed() { update(text ?? "") }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      resignFirstResponder()
      return false
    }
    override var intrinsicContentSize: CGSize {
      CGSize(width: UIView.noIntrinsicMetric, height: super.intrinsicContentSize.height)
    }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.placeholder = "Search"
    field.adjustsFontForContentSizeCategory = true
    field.autocorrectionType = .no
    field.autocapitalizationType = .none
    field.returnKeyType = .search
    field.accessibilityLabel = "Search vault"
    field.accessibilityIdentifier = "searchField"
    field.addTarget(field, action: #selector(Field.changed), for: .editingChanged)
    field.delegate = field
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    if field.text != query { field.text = query }
    field.update = { query = $0 }
    field.moveSelection = move
    field.closeSearch = close
    field.openSelection = openSelection
  }
  static func dismantleUIView(_ field: Field, coordinator: ()) { field.resignFirstResponder() }
}
