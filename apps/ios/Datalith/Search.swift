import SwiftUI

extension Palette {
  var searchHighlight: Color { Color(rgba: warning).opacity(0.3) }
}

struct Passage {
  let id = UUID()
  let hit: RankedHit
  let query: String

  let terms: [String]

  init(hit: RankedHit, query: String) {
    self.hit = hit
    self.query = query
    let snippet = hit.snippet as NSString
    var words: [String] = []
    for span in hit.highlights where span.end > span.start && span.end <= snippet.length {
      let range = NSRange(location: Int(span.start), length: Int(span.end - span.start))
      let word = snippet.substring(with: range)
      if !words.contains(word) { words.append(word) }
    }
    terms = words
  }

  func highlighted(_ value: AttributedString, color: Color) -> AttributedString {
    var result = value
    let display = String(value.characters)
    for word in terms {
      var start = display.startIndex
      while let range = display.range(of: word, options: [.caseInsensitive, .diacriticInsensitive],
                                      range: start..<display.endIndex), !range.isEmpty {
        start = range.upperBound
        if let part = Range(range, in: result) { result[part].backgroundColor = color }
      }
    }
    return result
  }

  func target(_ lines: [(UInt64, String)]) -> UInt64? {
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

struct SearchRequest: Equatable {
  let generation: Int
  let query: String
  let state: IndexState
  let index: ObjectIdentifier?
}

@Observable final class SearchResults {
  var presented = false
  var selection: UUID?
  var completed: SearchRequest?
  var position = ScrollPosition(idType: String.self)

  var rows: [SearchRow] = []
  var status: TextKey?
  var query = ""
  var pendingReturn: String?
}

struct Search: View {
  @Environment(Vault.self) var vault
  let inSheet: Bool
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  private var results: SearchResults { vault.search }

  private var request: SearchRequest {
    SearchRequest(
      generation: vault.generation, query: vault.query.trimmingCharacters(in: .whitespacesAndNewlines),
      state: vault.indexState, index: vault.catalog.map(ObjectIdentifier.init))
  }

  private func open(_ row: SearchRow) {
    results.pendingReturn = nil
    focused = false
    if inSheet { results.presented = false }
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

  private func update(_ key: SearchRequest) async {
    guard key != results.completed else { return }
    results.completed = nil
    let term = key.query
    if results.pendingReturn != term { results.pendingReturn = nil }
    if results.query != term {
      results.position = ScrollPosition(idType: String.self)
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
          results.rows = names + excerpts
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
    if results.status == nil { results.completed = key }
    if results.rows.isEmpty && results.status == nil { results.status = .noResults }
    if results.status != .indexing { results.pendingReturn = nil }
  }

  var body: some View {
    @Bindable var vault = vault
    @Bindable var results = vault.search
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
        }.scrollTargetLayout().padding(.horizontal, Tokens.space4)
      }.defaultScrollAnchor(.bottom).scrollDismissesKeyboard(.never)
        .scrollPosition($results.position, anchor: .bottom)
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
        Button(text(key: .cancel)) { vault.closeSearch() }
      }.padding(Tokens.space4)
    }
    .themedSurface()
    .onAppear { focused = true }
    .task(id: key) { await update(key) }
  }
}

private struct SearchResult: View {
  @Environment(\.square) private var square
  @Environment(\.colors) var colors
  let item: Entry
  let hit: RankedHit?

  private func excerpt(_ hit: RankedHit) -> AttributedString {
    var value = AttributedString(hit.snippet)
    for match in hit.highlights {
      let range = NSRange(location: Int(match.start), length: Int(match.end - match.start))
      if let indices = Range(range, in: hit.snippet), let span = Range(indices, in: value) {
        value[span].font = .subheadline.weight(.semibold)
        value[span].backgroundColor = colors.searchHighlight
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
              .padding(.horizontal, Tokens.space2).background(
                Color(rgba: colors.surfaceSunken),
                in: RoundedRectangle(cornerRadius: square ? Tokens.radiusNone : Tokens.radiusFull))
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
  let lines: () -> [(UInt64, String)]

  func body(content: Content) -> some View {
    content.task(id: vault.passage?.id) {
      guard let passage = vault.passage else { return }
      let target = passage.target(lines())
      await Task.yield()
      guard !Task.isCancelled else { return }
      if let target {
        position.scrollTo(id: target, anchor: .center)
      } else {
        position.scrollTo(edge: .top)
      }
    }
  }
}
