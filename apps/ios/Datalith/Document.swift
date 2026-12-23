import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.usesVerticalBar) var vertical
  @Environment(\.horizontalSizeClass) private var sizeClass
  @State private var keys = SourceEditor.Keys()
  @State private var draft = ""
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition(idType: UInt64.self)
  @State private var visible = ""
  @State private var searching = false
  @State private var confirming = false
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }

  var body: some View {
    Group {
      if let title = vault.newTitle {
        NewTitle(initial: title) { if let file = vault.current { submitTitle(file) } }
      } else if let writer = vault.autosave {
        SourceEditor(keys: keys, document: writer, note: vault.current?.icon == "note")
          .frame(maxWidth: Tokens.measure)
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
        Text(text(key: vault.entries.isEmpty ? .emptyVault : .choose)).frame(
          maxWidth: .infinity, maxHeight: .infinity
        )
        .accessibilityAction(named: text(key: .openDrawer)) { vault.drawer = true }
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
    .navigationTitle(vault.editing && vault.newTitle == nil ? vault.current?.title ?? "" : "")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if vault.editing {
        if let file = vault.current, vault.newTitle != nil {
          ToolbarItem(placement: .confirmationAction) {
            Button {
              submitTitle(file)
            } label: {
              commandLabel(.done, "check")
            }
          }
        } else {
          if vertical, #available(iOS 27.1, *) {
            ToolbarItemGroup(placement: .topBarLeading) {
              Button {
                keys.perform(.undo)
              } label: {
                commandLabel(.undo, "undo")
              }
              Menu {
                ForEach(keys.commands(note: vault.current?.icon == "note").dropFirst(), id: \.self)
                { command in
                  Button(text(key: command)) { keys.perform(command) }
                }
              } label: {
                Text(verbatim: "Aa")
              }.menuOrder(.fixed).accessibilityLabel(text(key: .format))
            }.axisBehavior(.verticalPreferred)
            ToolbarItem(placement: .topBarTrailing) {
              done
            }.axisBehavior(.verticalPreferred).visibilityPriority(.high)
          } else {
            if !vault.history.isEmpty {
              ToolbarItem(placement: .topBarLeading) { travel(back: true) }
            }
            ToolbarItem(placement: .topBarTrailing) {
              Button {
                searching = true
              } label: {
                commandLabel(.search, "search")
              }
            }
            ToolbarItem(placement: .confirmationAction) { done }
          }
        }
      } else if vault.adding {
        ToolbarItem(placement: .cancellationAction) {
          Button(action: cancel) { commandLabel(.cancel, "close") }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: vertical ? .bottomBar : .confirmationAction) {
          Button(action: appendTask) { commandLabel(.add, "plus") }
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
        }
      } else {
        if vault.current != nil {
          ToolbarItemGroup(placement: vertical ? .topBarLeading : .bottomBar) {
            travel(back: true)
            travel(back: false)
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
                vault.beginEditing(near: visible)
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
    .alert(
      text(key: .conflict),
      isPresented: Binding(get: { vault.conflict && !searching }, set: { vault.conflict = $0 })
    ) {
      Button(text(key: .keepCopy)) { vault.resolveConflict(keep: true) }
      Button(text(key: .reload), role: .destructive) { vault.resolveConflict(keep: false) }
      Button(text(key: .keepEditing), role: .cancel) {}
    }
    .alert(text(key: .discardChanges), isPresented: $confirming) {
      Button(text(key: .keepEditing), role: .cancel) { focused = true }
      Button(text(key: .discard), role: .destructive, action: discard)
    }
  }

  private var done: some View {
    Button {
      vault.finishEditing()
    } label: {
      commandLabel(.done, "check")
    }
    .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
  }

  private func travel(back: Bool) -> some View {
    let stack = back ? vault.history : vault.forward
    let recent = Array(stack.suffix(10).reversed())
    let sign = back ? -1 : 1
    let actions = ForEach(Array(recent.enumerated()), id: \.offset) { index, item in
      Button {
        vault.select(item, travel: sign * (index + 1))
      } label: {
        Label {
          Text(
            recent.contains { $0.title == item.title && $0.path != item.path }
              ? item.path : item.title)
        } icon: {
          Pixel(item.icon).image
        }
      }
    }
    return Menu {
      actions
    } label: {
      commandLabel(back ? .back : .forward, back ? "arrow-left" : "arrow-right")
    } primaryAction: {
      if let item = recent.first { vault.select(item, travel: sign) }
    }
    .disabled(recent.isEmpty)
    .menuOrder(.fixed)
    .accessibilityActions { actions }
  }

  private func submitTitle(_ file: Entry) {
    guard let value = vault.newTitle, !vault.busy else { return }
    if value == file.title || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      vault.newTitle = nil
      vault.beginEditing()
    } else {
      vault.perform(.rename(file, value.lowercased().hasSuffix(".md") ? value : value + ".md"))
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
  let submit: () -> Void

  var body: some View {
    TextField(
      text(key: .title), text: Binding(get: { vault.newTitle ?? "" }, set: { vault.newTitle = $0 }),
      selection: $selection
    )
    .font(.title.bold()).tint(Color(rgba: colors.accent)).focused($focused)
    .submitLabel(.next).onSubmit(submit)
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
