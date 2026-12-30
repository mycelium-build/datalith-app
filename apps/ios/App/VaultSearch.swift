import SwiftUI

struct Passage: Equatable {
  let id = UUID()
  let query: String
  let snippet: String
  let excerpt: String

  init(_ query: String, _ hit: RankedHit?) {
    self.query = query
    snippet = hit?.snippet.trimmingCharacters(in: CharacterSet(charactersIn: "… \n")) ?? ""
    if let hit, let range = hit.highlights.first {
      excerpt = (hit.snippet as NSString).substring(with: range.bounds)
    } else {
      excerpt = query
    }
  }

  func task(in source: String, rows: [TaskRow]) -> UInt64? {
    let lines = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    let terms = query.split(whereSeparator: \.isWhitespace).map(String.init)
    let candidates = rows.compactMap { row -> (line: UInt64, text: String)? in
      guard let i = Int(exactly: row.line), lines.indices.contains(i) else { return nil }
      return (row.line, String(lines[i]))
    }
    if let exact = candidates.first(where: { $0.text.localizedStandardContains(query) }) { return exact.line }
    if let all = candidates.first(where: { line in terms.allSatisfy { line.text.localizedStandardContains($0) } }) {
      return all.line
    }
    return candidates.first {
      $0.text.localizedStandardContains(excerpt) && snippet.localizedStandardContains($0.text)
    }?.line
  }
}

extension EnvironmentValues {
  @Entry var passage: Passage?
}

private extension MatchRange {
  var bounds: NSRange { NSRange(location: Int(start), length: Int(end - start)) }
}

extension OpenFolder {
  var searchIncomplete: Bool { provider.incompleteListing || !catalog.skippedFiles().isEmpty }

  @concurrent func searchUpdates(retry: Bool, publish: @MainActor @Sendable () async throws -> Void) async throws {
    func results(retry: Bool) async throws -> [String] {
      try await prepareSearch(retry: retry)
      try Task.checkCancellation()
      let skipped = catalog.skippedFiles()
      do {
        try await publish()
        return skipped
      } catch VaultError.Unavailable where catalog.state() != .error {
        // A refresh can start between the readiness check and the query, and finish before this catch.
        try await prepareSearch(retry: false)
        try Task.checkCancellation()
        try await publish()
        return catalog.skippedFiles()
      }
    }

    let skipped = try await results(retry: retry)
    if await downloads?.needsIndex == true { return }
    try await provider.followDownloads(skipped) {
      try Task.checkCancellation()
      try catalog.refresh()
      _ = try await results(retry: false)
    }
  }

  @concurrent func prepareSearch(retry: Bool = true) async throws {
    while catalog.state() == .loading {
      try await Task.sleep(for: .milliseconds(150))
    }
    // A provider can still be servicing a coordinated read when the catalog times out.
    if retry, searchIncomplete, await downloads?.needsIndex != true {
      try Task.checkCancellation()
      try catalog.refresh()
      try await prepareSearch(retry: false)
    }
  }
}

struct SearchRow: Identifiable {
  let entry: Entry
  var hit: RankedHit?
  var excerpt: AttributedString?
  var id: String { entry.path }

  func stillMatches(_ term: String) -> Bool {
    entry.displayTitle.localizedStandardContains(term) || hit?.snippet.localizedStandardContains(term) == true
  }

  static func merge(_ previous: [SearchRow], _ next: [SearchRow], files: [String: Entry]) -> [SearchRow] {
    var byPath = Dictionary(next.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
    let kept = previous.compactMap { row -> SearchRow? in
      guard files[row.id] != nil else { return nil }
      guard let fresh = byPath.removeValue(forKey: row.id) else { return row }
      // A score can change when another segment arrives. Keep the existing row height.
      return SearchRow(entry: fresh.entry, hit: fresh.hit, excerpt: row.excerpt)
    }
    return kept + next.compactMap { byPath.removeValue(forKey: $0.id) }
  }

  @concurrent static func ranked(query: String, catalog: MobileCatalog, partial: Bool, limit: Int32,
    highlight: Color
  ) async throws -> [SearchRow] {
    let hits = try partial ? catalog.searchAvailable(query: query, limit: limit)
      : catalog.search(query: query, limit: limit)
    return try hits.map { hit in
      try Task.checkCancellation()
      return SearchRow(entry: hit.item, hit: hit, excerpt: hit.excerpt(highlight: highlight))
    }
  }
}

struct SearchResults {
  private(set) var term = ""
  private var rows: [SearchRow] = []
  private var partial = false
  private var held: (rows: [SearchRow], partial: Bool)?
  private var submitted: String?
  var showingPartial: Bool { held?.partial ?? partial }

  func visible(for query: String) -> [SearchRow] {
    let displayed = held?.rows ?? rows
    if query != term && showingPartial { return displayed.filter { $0.stillMatches(query) } }
    return displayed
  }

  mutating func editing(_ query: String) {
    if submitted != query { submitted = nil }
  }

  mutating func submit(_ query: String) -> SearchRow? {
    guard !query.isEmpty else { return nil }
    if query != term || (showingPartial && visible(for: query).isEmpty) {
      submitted = query
      return nil
    }
    submitted = nil
    return visible(for: query).first
  }

  mutating func failed(for query: String) {
    self = SearchResults()
    term = query
  }

  mutating func scrolling(_ active: Bool) {
    if active {
      if held == nil && !rows.isEmpty { held = (rows, partial) }
    } else {
      held = nil
    }
  }

  @discardableResult
  mutating func show(_ next: [SearchRow], for query: String, partialFiles: [String: Entry]? = nil) -> SearchRow? {
    if query != term { held = nil }
    if query == term, let partialFiles {
      rows = SearchRow.merge(rows, next, files: partialFiles)
    } else {
      rows = next
    }
    term = query
    partial = partialFiles != nil
    return submitted == query ? submit(query) : nil
  }
}

struct VaultSearch: View {
  let folder: OpenFolder
  @Binding var query: String
  let recents: [Entry]
  let popover: Bool
  let retry: () -> Void
  let pick: (NoteTabs.Action) -> Void
  @Environment(\.dismiss) private var dismiss
  @FocusState private var focused: Bool
  @State private var selection: TextSelection?
  @State private var expanded = false
  @State private var matches = SearchResults()
  @State private var position = ScrollPosition()
  @State private var loading = false
  @State private var slowTerm: String?
  @State private var prepared: UUID?
  @State private var failure: String?
  private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
  private var currentRows: [SearchRow] { matches.visible(for: term) }

  // A second iPad window can change the palette while these results stay on screen.
  private struct Request: Equatable {
    let term: String
    let revision: UUID
    let light = Preferences.shared.light?.variant.colors.highlight
    let dark = Preferences.shared.dark?.variant.colors.highlight
  }

  @ViewBuilder private var searchStatus: some View {
    let waiting = loading || matches.term != term
    if let failure, matches.term == term {
      Text(failure).foregroundStyle(Colors.danger)
    } else if matches.showingPartial || !folder.listingFinished || folder.catalog.state() == .loading
      || (waiting && slowTerm == term) {
      Text("Still searching…").textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
    } else if !waiting {
      if folder.searchIncomplete || folder.downloads?.needsIndex == true {
        Text("Some files weren’t searched.").foregroundStyle(Colors.textMuted)
        if folder.downloads?.busy != true { Button("Try Again", action: retry) }
      } else if currentRows.isEmpty { Text("No Results").foregroundStyle(Colors.textMuted) }
    }
  }

  var body: some View {
    Group {
      if popover {
        VStack(spacing: Tokens.fib8) {
          field
          results
        }
        .padding(.vertical, Tokens.fib13)
        .frame(idealWidth: Tokens.popover, idealHeight: Tokens.popover)
      } else {
        results
          .scrollEdgeEffectStyle(.hard, for: .bottom)
          .safeAreaBar(edge: .bottom, spacing: 0) { field }
          .presentationDetents(expanded ? [.large] : [.fraction(0.25)])
          .onChange(of: query) { if !query.isEmpty { expanded = true } }
          .presentationDragIndicator(.visible)
          .onAppear { expanded = !query.isEmpty }
      }
    }
      .task(id: Request(term: term, revision: folder.revision)) { await search(term) }
      .task(id: term) { [term] in
        slowTerm = nil
        try? await Task.sleep(for: .milliseconds(300))
        if !Task.isCancelled { slowTerm = term }
      }
      .onChange(of: query) {
        matches.editing(term)
        folder.catalog.userActivity()
      }
      .presentationBackground(popover ? Colors.surface : Colors.surfaceSidebar)
      .onAppear { focused = true }
      .onReceive(NotificationCenter.default.publisher(for: UITextField.textDidBeginEditingNotification)) { event in
        guard let field = event.object as? UITextField, field.isFirstResponder,
          field.text == query, !query.isEmpty else { return }
        selection = TextSelection(range: query.startIndex..<query.endIndex)
      }
  }

  private var results: some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if term.isEmpty {
          Text("Recents").textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          ForEach(recents, id: \.path) { entry in row(SearchRow(entry: entry)) }
        } else {
          ForEach(currentRows) { item in row(item, for: matches.term) }
          searchStatus
        }
      }
      // Recents and ranked hits can have the same paths but different content.
      .id(term.isEmpty)
      .padding(.horizontal, Tokens.marginIos)
      .padding(.top, popover ? 0 : Tokens.fib34)
    }
    .onScrollPhaseChange { _, phase in
      matches.scrolling(phase != .idle)
      if phase != .idle { folder.catalog.userActivity() }
    }
    .scrollDismissesKeyboard(.interactively)
    .scrollPosition($position)
    .onChange(of: matches.term) { position.scrollTo(edge: .top) }
  }

  private var field: some View {
    HStack(spacing: Tokens.fib8) {
      HStack(spacing: popover ? Tokens.fib13 : Tokens.fib8) {
        PixelIcon(.search)
        TextField("Search the Vault", text: $query, selection: $selection, prompt: Text("Search the Vault").foregroundStyle(Colors.textMuted))
          .focused($focused)
          .autocorrectionDisabled()
          .textInputAutocapitalization(.never)
          .submitLabel(.search)
          .onSubmit { if let first = matches.submit(term) { open(first, for: term) } }
        if !query.isEmpty {
          Button { query = ""; focused = true } label: {
            PixelIcon(.close, size: Tokens.iconSm).frame(width: Tokens.rowIos, height: Tokens.rowIos)
          }
          .accessibilityLabel("Clear")
        }
      }
      .padding(.leading, popover ? Tokens.fib8 : Tokens.fib13)
      .frame(minHeight: popover ? Tokens.rowIos : Tokens.barIos)
      .background { if popover { Capsule().fill(Colors.surfaceControl) } }
      .glassEffect(popover ? .identity : .regular)
      if !popover {
        Button { dismiss() } label: { PixelIcon(.close) }
          .buttonStyle(RoundControl(.floating))
          .accessibilityLabel("Close")
      }
    }
    .foregroundStyle(Colors.text)
    .padding(.horizontal, popover ? Tokens.fib13 : Tokens.marginIos)
    .padding(.vertical, popover ? 0 : Tokens.fib13)
  }

  private func search(_ text: String) async {
    failure = nil
    guard !text.isEmpty else { matches = SearchResults(); loading = false; return }
    loading = true
    do {
      if folder.catalog.state() == .loading {
        let named = await Task.detached { [folder] in
          searchNames(entries: Array(folder.files.values), query: text).map { SearchRow(entry: $0) }
        }.value
        try Task.checkCancellation()
        if folder.catalog.state() == .loading {
          display(named, for: text, partial: true)
        }
      }
      var revision: UInt64 = 0
      while folder.catalog.state() == .loading {
        let next = folder.catalog.searchRevision()
        if next != revision {
          revision = next
          try await publish(text, partial: true)
        }
        try await Task.sleep(for: .milliseconds(120))
      }
      if !folder.listingFinished, folder.catalog.state() != .error {
        try await publish(text)
        return
      }
      try await folder.searchUpdates(retry: prepared != folder.revision) {
        prepared = folder.revision
        revision = folder.catalog.searchRevision()
        try await publish(text)
        loading = folder.catalog.verificationRemaining().remaining > 0
      }
      while folder.catalog.verificationRemaining().remaining > 0 {
        loading = true
        try await Task.sleep(for: .milliseconds(300))
        let next = folder.catalog.searchRevision()
        if next != revision {
          revision = next
          try await publish(text)
        }
      }
      if folder.catalog.searchRevision() != revision { try await publish(text) }
      loading = false
    } catch {
      guard !Task.isCancelled else { return }
      matches.failed(for: text)
      failure = (error as? VaultError)?.message ?? error.localizedDescription
      loading = false
    }
  }

  private func publish(_ text: String, partial: Bool = false) async throws {
    let ranked = try await SearchRow.ranked(query: text, catalog: folder.catalog, partial: partial,
      limit: Preferences.shared.searchLimit, highlight: Colors.highlight)
    try Task.checkCancellation()
    display(ranked, for: text, partial: partial)
  }

  private func display(_ rows: [SearchRow], for text: String, partial: Bool) {
    if let first = matches.show(rows, for: text, partialFiles: partial ? folder.files : nil) {
      open(first, for: text)
    }
  }

  private func open(_ item: SearchRow, for text: String) {
    guard text == term else { return }
    dismiss()
    pick(term.isEmpty ? .open(item.entry) : .result(item.entry, Passage(term, item.hit)))
  }

  private func row(_ item: SearchRow, for text: String = "") -> some View {
    let singleLine = item.excerpt == nil && item.entry.parent.isEmpty
    return Button { open(item, for: text) } label: {
      HStack(alignment: .top, spacing: Tokens.fib13) {
        PixelIcon(Icon(rawValue: item.entry.icon) ?? .file)
        VStack(alignment: .leading, spacing: Tokens.fib5) {
          HStack {
            Text(name(item.entry.displayTitle, term: text)).textStyle(.ui).lineLimit(1)
            Spacer()
            if let hit = item.hit {
              let color = hit.displayScore == 100 ? Colors.prioCInk : Colors.prioDInk
              Text(hit.score.formatted(.number.precision(.fractionLength(2))))
                .textStyle(.caption).foregroundStyle(color)
                .padding(.horizontal, Tokens.fib8).padding(.vertical, Tokens.fib2)
                .background(color.opacity(0.13))
            }
          }
          if let excerpt = item.excerpt {
            Text(excerpt).lineLimit(3).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          } else if !item.entry.parent.isEmpty {
            Text(item.entry.parent).lineLimit(1).textStyle(.caption).foregroundStyle(Colors.textMuted)
          }
        }
      }
      .foregroundStyle(Colors.text)
      .multilineTextAlignment(.leading)
      .padding(.vertical, popover ? Tokens.fib5 : Tokens.fib13)
      .frame(maxWidth: .infinity, minHeight: popover ? (singleLine ? Tokens.rowIos : Tokens.rowRecent) : nil,
        alignment: .leading)
      .contentShape(Rectangle())
    }
    .buttonStyle(TouchStyle())
    .overlay(alignment: .bottom) { Colors.hairline.frame(height: Tokens.borderWidth) }
  }

  private func name(_ title: String, term: String) -> AttributedString {
    var result = AttributedString(title)
    guard !term.isEmpty else { return result }
    for range in TextMatches(term, in: title, options: [.caseInsensitive, .diacriticInsensitive]).ranges {
      result.highlight(range)
    }
    return result
  }
}

private extension RankedHit {
  func readable(body: String, terms: [String]) -> String {
    if item.path.hasSuffix(".base") {
      let names = body.matches(of: /\bname:\s*["']?([^"'\[\]{}:]+?)(?=\s+[\w.-]+:|\s+- |["'…]|$)/)
        .map { String($0.1) }
      return (names + terms.filter { word in !names.contains { $0.localizedStandardContains(word) } })
        .joined(separator: " · ")
    }
    return body
  }

  func excerpt(highlight: Color) -> AttributedString? {
    guard !snippet.isEmpty else { return nil }
    let terms = highlights.map { (snippet as NSString).substring(with: $0.bounds) }
    let body = snippet.replacing(/^\s*---\s+[\w.-]+:\s+.*?\s+---(?:\s+|$)/, with: "")
    let words = readable(body: body, terms: terms)
    let text = searchExcerpt(words, task: item.icon == "todo", terms: terms)
    var result = AttributedString(text)
    for word in Set(terms) where !word.isEmpty {
      for range in TextMatches(word, in: text, options: [.caseInsensitive, .diacriticInsensitive]).ranges {
        if let bounds = Range(range, in: result) { result[bounds].backgroundColor = highlight }
      }
    }
    return result
  }
}

func searchExcerpt(_ raw: String, task: Bool = false, terms: [String] = []) -> String {
  var words = raw
  if task {
    words = words.replacing(/(?:^|\s(?=x\s|\([A-Z]\)\s))(?:x\s+)?(?:\([A-Z]\)\s+)?(?:\d{4}-\d\d-\d\d\s+){1,2}/, with: " · ")
  }
  words = words
    .replacing(/!\[\[[^\]|]+\|\d+(?:x\d+)?\]\]/, with: "")
    .replacing(/!?\[\[([^\]|]*\|)?([^\]]+)\]\]/) { String($0.2) }
    .replacing(/(?:!?\[|^…)([^\[\]]*)\]\([^)]+…$/) { ($0.0.hasPrefix("…") ? "…" : "") + $0.1 + "…" }
    .replacing(/^…([^\[\]]*)\]\([^)]+\)(?:\s+>+(?=\s))?/) { "…" + $0.1 }
    .replacing(/!?\[([^\]]+)\]\([^)]+\)(?:\s+>+(?=\s))?/) { String($0.1) }
    .replacing(/^…([^\[\]]*)\]\]/) { "…" + String($0.1) }
    .replacing(/(?:!?\[\[|!\[)([^\]]*…)$/) { String($0.1) }
  if words.filter({ $0 == "|" }).count >= 2 {
    words = words
      .replacing(/(?:\|\s*:?-{2,}:?\s*)+\|/, with: "|")
      .replacing(/(?:\s*\|\s*)+/, with: " · ")
  }
  let cleaned = words
    .replacing(/(?:^|\s)(?:#{1,6}|[-*] \[[ xX]\])\s+/, with: " ")
    .replacing(/^(?:>|[-*]|\x60{3}\S*)\s+/, with: "")
    .replacing(/(^|\W)(\*\*|__|\x60)(\S(?:.*?\S)?)\2(?!\w)/) { String($0.1) + String($0.3) }
    .replacing(/\s+/, with: " ")
    .trimmingCharacters(in: CharacterSet(charactersIn: " ·"))
  var result = cleaned
  for term in terms where !term.isEmpty && !result.localizedStandardContains(term) {
    if !result.isEmpty { result += " · " }
    result += term
  }
  return result
}
