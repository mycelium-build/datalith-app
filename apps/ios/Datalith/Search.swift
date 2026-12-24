import SwiftUI

struct Passage {
  let id = UUID()
  let hit: RankedHit
  let query: String

  func target(_ lines: [(UInt64, String)]) -> UInt64? {
    let snippet = hit.snippet as NSString
    let terms = hit.highlights.map {
      snippet.substring(with: NSRange(location: Int($0.start), length: Int($0.end - $0.start)))
    }
    let context = hit.snippet.trimmingCharacters(in: CharacterSet(charactersIn: "… "))
    for word in [context, query] + terms where !word.isEmpty {
      if let line = lines.first(where: { $0.1.localizedStandardContains(word) }) { return line.0 }
    }
    let words = Set(context.lowercased().split { !$0.isLetter && !$0.isNumber })
    let nearby = lines.map { line in
      (line.0, words.intersection(line.1.lowercased().split { !$0.isLetter && !$0.isNumber }).count)
    }
    return nearby.filter { $0.1 > 0 }.max { $0.1 < $1.1 }?.0
  }
}

struct SearchRow: Identifiable {
  let item: Entry
  var hit: RankedHit?
  var id: String { (hit == nil ? "name:" : "text:") + item.path }
}

@Observable final class SearchResults {
  var rows: [SearchRow] = []
  var status: TextKey?
  var query = ""
  var pendingReturn: String?
}

struct Search: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  @State private var results = SearchResults()

  private struct Request: Equatable {
    let generation: Int
    let query: String
    let state: IndexState
    let index: ObjectIdentifier?
  }

  private var request: Request {
    Request(
      generation: vault.generation, query: vault.query.trimmingCharacters(in: .whitespacesAndNewlines),
      state: vault.indexState, index: vault.catalog.map(ObjectIdentifier.init))
  }

  private func open(_ row: SearchRow) {
    results.pendingReturn = nil
    focused = false
    dismiss()
    vault.select(row.item, hit: row.hit)
  }

  private func submit() {
    let term = request.query
    guard !term.isEmpty else { return }
    if results.query == term, let first = results.rows.first {
      open(first)
    } else {
      results.pendingReturn = term
    }
  }

  private func update(_ key: Request) async {
    let term = key.query
    if results.pendingReturn != term { results.pendingReturn = nil }
    if results.query != term {
      results.rows = []
      results.status = nil
      results.query = term
    }
    guard !term.isEmpty else { return }
    let entries = vault.entries
    let names = await Task.detached(priority: .userInitiated) {
      searchNames(entries: entries, query: term).map { SearchRow(item: $0) }
    }.value
    guard !Task.isCancelled, key == request else { return }
    results.rows = names
    results.status = nil
    if results.pendingReturn == term, let first = names.first { return open(first) }
    if term.count >= 3 {
      switch key.state {
      case .loading: results.status = .indexing
      case .error: results.status = .unavailable
      case .empty: break
      case .ready:
        guard let index = vault.catalog else { return }
        do {
          let excerpts = try await Task.detached(priority: .userInitiated) {
            try index.search(query: term).filter { !$0.highlights.isEmpty }
              .prefix(25).map { SearchRow(item: $0.item, hit: $0) }
          }.value
          guard !Task.isCancelled, key == request else { return }
          results.rows += excerpts
          if results.pendingReturn == term, let first = results.rows.first { return open(first) }
        } catch {
          guard !Task.isCancelled, key == request else { return }
          switch error {
          case VaultError.CacheBusy:
            results.status = .indexing
            vault.foreground()
          case VaultError.Indexing: results.status = .indexing
          default: results.status = .unavailable
          }
        }
      }
    }
    if results.rows.isEmpty && results.status == nil { results.status = .noResults }
    if results.status != .indexing { results.pendingReturn = nil }
  }

  var body: some View {
    @Bindable var vault = vault
    let key = request
    VStack(spacing: 0) {
      ScrollView {
        LazyVStack(spacing: 0) {
          if results.query == key.query {
            ForEach(results.rows.reversed()) { row in
              Button { open(row) } label: {
                SearchResult(item: row.item, hit: row.hit)
                  .padding(.vertical, Tokens.space2)
                  .frame(minHeight: Tokens.rowIos)
                  .contentShape(Rectangle())
              }.buttonStyle(.plain)
                .accessibilityIdentifier(row.id)
              Divider()
            }
          }
        }.padding(.horizontal, Tokens.space4)
      }.defaultScrollAnchor(.bottom).scrollDismissesKeyboard(.never)
        .id(key.query)
        .overlay {
          if results.rows.isEmpty, results.query == key.query, let status = results.status {
            if status == .indexing {
              ProgressView(text(key: status))
            } else {
              Text(text(key: status)).foregroundStyle(.secondary)
            }
          }
        }
      HStack {
        HStack(spacing: Tokens.space3) {
          Pixel("search", Tokens.iconSm).foregroundStyle(.secondary)
          TextField(text(key: .search), text: $vault.query)
            .focused($focused)
            .submitLabel(.search).onSubmit(submit)
            .tint(Color(rgba: colors.accent))
        }
        .padding(.horizontal, Tokens.space3).frame(minHeight: Tokens.rowIos)
        .overlay {
          Rectangle().strokeBorder(
            Color(rgba: focused ? colors.accent : colors.textMuted), lineWidth: Tokens.focusWidth
          ).allowsHitTesting(false)
        }
        Button(text(key: .cancel)) { dismiss() }
      }.padding(Tokens.space4)
    }
    .onAppear { focused = true }
    .task(id: key) { await update(key) }
  }
}

private struct SearchResult: View {
  @Environment(\.colors) var colors
  let item: Entry
  let hit: RankedHit?

  private func excerpt(_ hit: RankedHit) -> AttributedString {
    var value = AttributedString(hit.snippet)
    for match in hit.highlights {
      let range = NSRange(location: Int(match.start), length: Int(match.end - match.start))
      if let indices = Range(range, in: hit.snippet), let span = Range(indices, in: value) {
        value[span].font = .subheadline.weight(.semibold)
        value[span].backgroundColor = Color(rgba: colors.warning).opacity(0.3)
      }
    }
    return value
  }

  var body: some View {
    HStack(alignment: .top) {
      Pixel(item.icon)
      VStack(alignment: .leading, spacing: Tokens.space1) {
        HStack(alignment: .firstTextBaseline) {
          Text(item.title).bold()
          Spacer()
          if let hit {
            Text(hit.displayScore, format: .number)
              .fixedSize()
              .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
              .padding(.horizontal, Tokens.space2).background(.quaternary, in: Capsule())
          }
        }
        if !item.parent.isEmpty {
          Text(item.parent).font(.caption).foregroundStyle(.secondary)
        }
        if let hit { Text(excerpt(hit)).font(.subheadline) }
      }
    }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
  }
}

struct PassageScroll: ViewModifier {
  @Environment(Vault.self) var vault
  @Binding var position: ScrollPosition
  @Binding var marked: UInt64?
  let lines: () -> [(UInt64, String)]

  func body(content: Content) -> some View {
    content.task(id: vault.passage?.id) {
      guard let passage = vault.passage else { return }
      let target = passage.target(lines())
      await Task.yield()
      guard !Task.isCancelled else { return }
      marked = target
      if let target {
        position.scrollTo(id: target, anchor: .center)
      } else {
        position.scrollTo(edge: .top)
      }
      try? await Task.sleep(for: .seconds(2))
      guard !Task.isCancelled else { return }
      marked = nil
      vault.passage = nil
    }
  }
}
