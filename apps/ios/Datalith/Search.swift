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

struct Search: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  @State private var matches: [RankedHit] = []
  @State private var status: TextKey?

  private struct Request: Equatable {
    let generation: Int
    let query: String
    let state: IndexState
    let index: ObjectIdentifier?
  }

  private func open(_ hit: RankedHit) {
    focused = false
    dismiss()
    vault.select(hit.item, hit: hit)
  }

  var body: some View {
    @Bindable var vault = vault
    VStack(spacing: 0) {
      List(matches, id: \.item.path) { hit in
        Button {
          open(hit)
        } label: {
          SearchResult(hit: hit)
        }.buttonStyle(.plain)
      }.listStyle(.plain).scrollDismissesKeyboard(.never)
        .overlay {
          if let status {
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
            .submitLabel(.search).onSubmit { if let first = matches.first { open(first) } }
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
    .task(
      id: Request(
        generation: vault.generation, query: vault.query, state: vault.indexState,
        index: vault.catalog.map(ObjectIdentifier.init)
      )
    ) {
      matches = []
      status = nil
      let term = vault.query.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !term.isEmpty else { return }
      guard term.count >= 3 else {
        status = .keepTyping
        return
      }
      switch vault.indexState {
      case .loading: status = .indexing
      case .error: status = .unavailable
      case .empty: status = .noResults
      case .ready:
        guard let index = vault.catalog else { return }
        do {
          let hits = try await Task.detached { try index.search(query: term) }.value
          guard !Task.isCancelled, index === vault.catalog, vault.indexState == .ready else {
            return
          }
          matches = Array(hits.prefix(25))
          if matches.isEmpty { status = .noResults }
        } catch VaultError.CacheBusy {
          guard !Task.isCancelled, index === vault.catalog else { return }
          status = .indexing
          vault.foreground()
        } catch VaultError.Indexing {
          if !Task.isCancelled { status = .indexing }
        } catch { if !Task.isCancelled { status = .unavailable } }
      }
    }
  }
}

private struct SearchResult: View {
  @Environment(\.colors) var colors
  let hit: RankedHit

  private var excerpt: AttributedString {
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
      Pixel(hit.item.icon)
      VStack(alignment: .leading, spacing: Tokens.space1) {
        HStack(alignment: .firstTextBaseline) {
          Text(hit.item.title).bold()
          Spacer()
          Text(hit.displayScore, format: .number)
            .fixedSize()
            .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            .padding(.horizontal, Tokens.space2).background(.quaternary, in: Capsule())
        }
        if !hit.item.parent.isEmpty {
          Text(hit.item.parent).font(.caption).foregroundStyle(.secondary)
        }
        if !hit.snippet.isEmpty { Text(excerpt).font(.subheadline) }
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
