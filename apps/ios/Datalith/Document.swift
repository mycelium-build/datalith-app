import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.usesVerticalBar) var vertical
  @State private var draft = ""
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition()
  @State private var selection: TextSelection?
  @State private var visible = ""
  @State private var finding = false
  @State private var searching = false
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }

  var body: some View {
    Group {
      if vault.editing {
        TextEditor(text: $draft, selection: $selection).focused($focused).font(
          vault.current?.icon == "note" ? fonts.reading.font() : fonts.code.font()
        )
        .findNavigator(isPresented: $finding)
        .padding(.horizontal, Tokens.space4)
      } else if let file = vault.current {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space3) {
            Text(file.title).foregroundStyle(
              vault.readOnly ? Color(rgba: colors.textMuted) : .primary
            ).font(fonts.heading(file.title.count > 16 ? 1 : 0))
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
        }.scrollEdgeEffectStyle(.hard, for: .top).scrollPosition($position).frame(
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
      if vault.editing {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            vault.editing = false
          } label: {
            commandLabel(.cancel, "close")
          }
        }
        ToolbarSpacer(.flexible, placement: .bottomBar)
        ToolbarItem(placement: .bottomBar) {
          Button(action: save) { commandLabel(.save, "check") }
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
        }
        ToolbarItemGroup(placement: .keyboard) {
          Button {
            finding = true
          } label: {
            commandLabel(.search, "search")
          }.accessibilityLabel(text(key: .search))
          if vault.current?.icon == "note" {
            Button {
              insert("**", "**")
            } label: {
              Text(verbatim: "B").bold().frame(width: Tokens.rowIos, height: Tokens.rowIos)
                .contentShape(Rectangle())
            }.accessibilityLabel(text(key: .bold))
            Button {
              insert("*", "*")
            } label: {
              Text(verbatim: "I").italic().frame(width: Tokens.rowIos, height: Tokens.rowIos)
                .contentShape(Rectangle())
            }.accessibilityLabel(text(key: .italic))
            Button {
              insert("[", "]()")
            } label: {
              commandLabel(.link, "link")
            }.accessibilityLabel(text(key: .link))
            Button {
              insert("# ", lineStart: true)
            } label: {
              Text(verbatim: "H").frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(
                Rectangle())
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
          Button(action: save) {
            commandLabel(.save, "check").foregroundStyle(Color(rgba: colors.accent))
          }.accessibilityLabel(
            text(key: .save))
        }
      } else if !vault.adding {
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
                if !vault.adding { draft = "" }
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
    .toolbarVisibility(vault.adding ? .hidden : .visible, for: .bottomBar)
    .preferDocumentActions()
    .tint(Color(rgba: colors.text))
    .sheet(isPresented: $searching) { Search() }
    .safeAreaInset(edge: .bottom) {
      if vault.adding {
        HStack {
          Button {
            vault.adding = false
          } label: {
            command("close")
          }.accessibilityLabel(text(key: .close))
          TextField(text(key: .addTask), text: $draft).focused($focused).onSubmit(appendTask)
          Button(action: appendTask) { command("plus") }.accessibilityLabel(text(key: .add))
        }.overlay(
          Rectangle().strokeBorder(.tint, lineWidth: Tokens.focusWidth).allowsHitTesting(false)
        ).padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      }
    }
  }
  private func command(_ icon: String) -> some View {
    Pixel(icon).frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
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
  @State private var query = ""
  var body: some View {
    NavigationStack {
      List(
        vault.entries.filter { item in
          item.readable
            && (query.isEmpty || item.path.localizedCaseInsensitiveContains(query)
              || (try? vault.read(item).localizedCaseInsensitiveContains(query)) == true)
        }, id: \.path
      ) { item in
        Button(item.path) {
          dismiss()
          vault.select(item)
        }
      }.searchable(text: $query).navigationTitle(text(key: .search))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { Button(text(key: .close)) { dismiss() } }
    }
  }
}
