import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.usesVerticalBar) var vertical
  @Environment(\.horizontalSizeClass) private var sizeClass
  private var editingMenu: Bool { vertical || sizeClass == .regular }
  @State private var draft = ""
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition(idType: UInt64.self)
  @State private var selection: TextSelection?
  @State private var visible = ""
  @State private var finding = false
  @State private var searching = false
  @State private var confirming = false
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }

  var body: some View {
    Group {
      if vault.editing {
        TextEditor(text: $draft, selection: $selection).focused($focused).font(
          vault.current?.icon == "note" ? fonts.reading.font() : fonts.code.font()
        )
        .tint(Color(rgba: colors.accent))
        .frame(maxWidth: Tokens.measure)
        .scrollEdgeEffectStyle(.hard, for: .vertical)
        .findNavigator(isPresented: $finding)
        .padding(.horizontal, Tokens.space4)
      } else if let file = vault.current {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space3) {
            Heading(AttributedString(file.title))
              .padding(.horizontal, Tokens.space6)
              .accessibilityAction(named: "Open drawer") { vault.drawer = true }
            if isList {
              Checklist(options: $options)
            } else if file.icon == "base" {
              Text(vault.source).font(fonts.code.font()).padding(Tokens.space6)
            } else {
              Reader(source: vault.source, visible: $visible).padding(.horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
        }.scrollEdgeEffectStyle(.hard, for: .vertical).scrollPosition($position, anchor: .top)
          .frame(
            maxWidth: .infinity
          )
          .onChange(of: options) { position.scrollTo(edge: .top) }
      } else {
        Text(text(key: .choose)).frame(maxWidth: .infinity, maxHeight: .infinity)
          .accessibilityAction(named: "Open drawer") { vault.drawer = true }
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
    .navigationTitle(vault.editing ? vault.current?.title ?? "" : "")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if vault.composing {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            cancel()
          } label: {
            commandLabel(.cancel, "close")
          }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: vertical ? .bottomBar : .confirmationAction) {
          Button(action: vault.adding ? appendTask : save) {
            commandLabel(vault.adding ? .add : .save, vault.adding ? "plus" : "check")
          }
          .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
        }
        if vault.editing {
          if editingMenu {
            ToolbarItem(placement: .topBarTrailing) {
              Menu {
                editingCommands
              } label: {
                commandLabel(.edit, "pen")
              }
            }
          } else {
            ToolbarItemGroup(placement: .keyboard) { editingCommands }
          }
        }
      } else {
        if vault.current != nil {
          ToolbarItemGroup(placement: vertical ? .topBarLeading : .bottomBar) {
            Button {
              if let entry = vault.history.last { vault.select(entry, travel: -1) }
            } label: {
              commandLabel(.back, "arrow-left")
            }.disabled(vault.history.isEmpty)
            Button {
              if let entry = vault.forward.last { vault.select(entry, travel: 1) }
            } label: {
              commandLabel(.forward, "arrow-right")
            }.disabled(vault.forward.isEmpty)
          }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: .bottomBar) {
          Button {
            searching = true
          } label: {
            commandLabel(.search, "search")
          }
        }.visibilityPriority(.high)
        if isList {
          TaskMenus(options: $options)
        } else if vault.current != nil {
          ToolbarItem(placement: .bottomBar) {
            ShareLink(item: vault.source) { commandLabel(.share, "share") }
          }
        }
        if vault.current != nil && !vault.readOnly {
          ToolbarSpacer(vertical ? .fixed : .flexible, placement: .bottomBar)
          ToolbarItem(placement: .bottomBar) {
            Button {
              if isList {
                draft = ""
                vault.adding = true
                focused = true
              } else {
                draft = vault.source
                selection = TextSelection(
                  insertionPoint: draft.range(of: visible)?.lowerBound ?? draft.startIndex)
                vault.editing = true
                focused = true
              }
            } label: {
              commandLabel(isList ? .add : .edit, isList ? "plus" : "pen")
            }
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
          }.visibilityPriority(.high)
        }
      }
    }
    .toolbarVisibility(vault.composing && !vertical ? .automatic : .visible, for: .bottomBar)
    .preferDocumentActions()
    .tint(Color(rgba: colors.text))
    .sheet(isPresented: $searching) { Search() }
    .safeAreaInset(edge: .bottom) {
      if vault.adding {
        TextField(text(key: .addTask), text: $draft).focused($focused)
          .tint(Color(rgba: colors.accent)).onSubmit(appendTask)
          .padding(Tokens.space3)
          .overlay(
            Rectangle().strokeBorder(
              Color(rgba: focused ? colors.accent : colors.textMuted), lineWidth: Tokens.focusWidth
            ).allowsHitTesting(false)
          )
          .padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      }
    }
    .onChange(of: sizeClass) {
      if vault.composing { focused = true }
    }
    .alert(text(key: .discardChanges), isPresented: $confirming) {
      Button(text(key: .keepEditing), role: .cancel) { focused = true }
      Button(text(key: .discard), role: .destructive, action: discard)
    }
  }

  @ViewBuilder private var editingCommands: some View {
    Button {
      finding = true
    } label: {
      commandLabel(.search, "search")
    }.accessibilityLabel(text(key: .search))
    if vault.current?.icon == "note" {
      Button {
        insert("**", "**")
      } label: {
        Text(verbatim: editingMenu ? text(key: .bold) : "B").bold()
      }.accessibilityLabel(text(key: .bold))
      Button {
        insert("*", "*")
      } label: {
        Text(verbatim: editingMenu ? text(key: .italic) : "I").italic()
      }.accessibilityLabel(text(key: .italic))
      Button {
        insert("[", "]()")
      } label: {
        commandLabel(.link, "link")
      }.accessibilityLabel(text(key: .link))
      Button {
        insert("# ", lineStart: true)
      } label: {
        Text(verbatim: editingMenu ? text(key: .heading) : "H")
      }.accessibilityLabel(text(key: .heading))
      Button {
        insert("- [ ] ", lineStart: true)
      } label: {
        commandLabel(.addTask, "todo")
      }.accessibilityLabel(text(key: .addTask))
      Button {
        insert("    ", lineStart: true)
      } label: {
        commandLabel(.indent, "arrow-right")
      }.accessibilityLabel(text(key: .indent))
    }
  }

  private func cancel() {
    if draft != (vault.adding ? "" : vault.source) { confirming = true } else { discard() }
  }

  private func discard() {
    vault.editing = false
    vault.adding = false
    focused = false
  }

  private func save() {
    if vault.save(draft) { vault.editing = false }
  }

  private func insert(_ prefix: String, _ suffix: String = "", lineStart: Bool = false) {
    guard case .selection(let range) = selection?.indices else { return }
    let start = lineStart ? draft.lineRange(for: range).lowerBound : range.lowerBound
    let content = String(draft[start..<range.upperBound])
    let offset = draft.distance(from: draft.startIndex, to: start) + prefix.count
    draft.replaceSubrange(start..<range.upperBound, with: prefix + content + suffix)
    let cursor = draft.index(draft.startIndex, offsetBy: offset + content.count)
    selection = TextSelection(insertionPoint: cursor)
  }

  private func appendTask() {
    guard !draft.trimmingCharacters(in: .whitespaces).isEmpty else { return }
    if vault.save(addTask(source: vault.source, input: draft)) {
      let line = UInt64(vault.source.components(separatedBy: "\n").count - 2)
      options = TaskOptions()
      draft = ""
      focused = true
      Task { @MainActor in
        await Task.yield()
        position.scrollTo(id: line, anchor: .bottom)
      }
    }
  }
}

private struct Search: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  @State private var query = ""
  @FocusState private var focused: Bool

  @State private var matches: [RankedHit] = []

  private struct Request: Equatable {
    let query: String
    let state: IndexState
  }

  var body: some View {
    NavigationStack {
      VStack(spacing: 0) {
        TextField(text(key: .search), text: $query)
          .focused($focused).textFieldStyle(.roundedBorder)
          .tint(Color(rgba: colors.accent)).padding(Tokens.space4)
        List(matches, id: \.item.path) { hit in
          Button {
            dismiss()
            vault.select(hit.item)
          } label: {
            SearchResult(hit: hit)
          }.buttonStyle(.plain)
        }.listStyle(.plain).scrollDismissesKeyboard(.never)
      }
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            dismiss()
          } label: {
            commandLabel(.close, "close")
          }
        }
      }
      .onAppear { focused = true }
      .task(id: Request(query: query, state: vault.indexState)) {
        matches = []
        let term = query
        guard !term.isEmpty else { return }
        if vault.indexState == .error {
          vault.error = text(key: .unavailable)
          return
        }
        guard vault.indexState == .ready, let index = vault.catalog else { return }
        do {
          let hits = try await Task.detached { try index.search(query: term) }.value
          guard !Task.isCancelled, term == query, index === vault.catalog,
            vault.indexState == .ready else { return }
          matches = hits
        } catch {
          if !Task.isCancelled && vault.indexState == .ready { vault.error = text(key: .unavailable) }
        }
      }
    }
  }
}

private struct SearchResult: View {
  let hit: RankedHit

  private var excerpt: AttributedString {
    var value = AttributedString(hit.snippet)
    for match in hit.highlights {
      let range = NSRange(location: Int(match.start), length: Int(match.end - match.start))
      if let indices = Range(range, in: hit.snippet), let span = Range(indices, in: value) {
        value[span].inlinePresentationIntent = .stronglyEmphasized
      }
    }
    return value
  }

  var body: some View {
    VStack(alignment: .leading, spacing: Tokens.space1) {
      HStack {
        Text(hit.item.path)
        Spacer()
        Text(hit.score, format: .number.precision(.fractionLength(2)))
          .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
          .padding(.horizontal, Tokens.space2).background(.quaternary, in: Capsule())
      }
      Text(excerpt).font(.subheadline).lineLimit(3)
    }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
  }
}
