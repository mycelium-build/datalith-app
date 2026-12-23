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
      if let title = vault.newTitle {
        NewTitle(initial: title)
      } else if vault.editing {
        TextEditor(text: $draft, selection: $selection).focused($focused).font(
          vault.current?.icon == "note" ? fonts.reading.font() : fonts.code.font()
        )
        .tint(Color(rgba: colors.accent))
        .frame(maxWidth: Tokens.measure)
        .scrollEdgeEffectStyle(.hard, for: .vertical)
        .findNavigator(isPresented: $finding)
        .onAppear { focused = true }
        .padding(.horizontal, Tokens.space4)
      } else if let file = vault.current {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space3) {
            Heading(AttributedString(file.title))
              .padding(.horizontal, Tokens.space6)
              .accessibilityAction(named: text(key: .openDrawer)) { vault.drawer = true }
            if isList {
              Checklist(options: $options, position: $position)
            } else if file.icon == "base" {
              Text(vault.source).font(fonts.code.font()).padding(Tokens.space6)
            } else {
              Reader(source: vault.source, visible: $visible, position: $position).padding(
                .horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
        }.scrollEdgeEffectStyle(.hard, for: .vertical).scrollPosition($position, anchor: .top)
          .frame(
            maxWidth: .infinity
          )
          .onChange(of: vault.passage?.id) { if vault.passage != nil { options = TaskOptions() } }
          .onChange(of: options) { position.scrollTo(edge: .top) }
      } else {
        Text(text(key: .choose)).frame(maxWidth: .infinity, maxHeight: .infinity)
          .accessibilityAction(named: text(key: .openDrawer)) { vault.drawer = true }
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
    .navigationTitle(vault.editing && vault.newTitle == nil ? vault.current?.title ?? "" : "")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if vault.newTitle != nil {
      } else if vault.composing {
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
            if let file = vault.current, let url = vault.shareURL(file) {
              ShareLink(item: url) { commandLabel(.share, "share") }
            } else {
              ShareLink(item: vault.source) { commandLabel(.share, "share") }
            }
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
    let value = draft
    vault.save({ _ in value }) { vault.editing = false }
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
    let input = draft
    vault.save({ addTask(source: $0, input: input) }) {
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

private struct NewTitle: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  @State private var selection: TextSelection?
  let initial: String

  var body: some View {
    TextField(
      text(key: .title), text: Binding(get: { vault.newTitle ?? "" }, set: { vault.newTitle = $0 }),
      selection: $selection
    )
    .font(.title.bold()).tint(Color(rgba: colors.accent)).focused($focused)
    .submitLabel(.next).onSubmit {
      guard let entry = vault.current, let value = vault.newTitle else { return }
      if value == entry.title || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        vault.newTitle = nil
      } else {
        vault.perform(.rename(entry, value.lowercased().hasSuffix(".md") ? value : value + ".md"))
      }
    }
    .padding(Tokens.space6).frame(
      maxWidth: Tokens.measure, maxHeight: .infinity, alignment: .topLeading
    )
    .task {
      focused = true
      await Task.yield()
      selection = TextSelection(range: initial.startIndex..<initial.endIndex)
    }
  }
}
