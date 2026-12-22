import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @State private var draft = ""
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition()
  @State private var selection: TextSelection?
  @State private var visible = ""
  @State private var adding = false
  @State private var searching = false
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }

  var body: some View {
    Group {
      if vault.editing {
        TextEditor(text: $draft, selection: $selection).focused($focused).font(fonts.code.font())
          .padding(.horizontal, Tokens.space4)
      } else if let file = vault.current {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space3) {
            Text(file.title).font(fonts.heading(file.title.count > 16 ? 1 : 0))
              .padding(.horizontal, Tokens.space6)
            if isList {
              Checklist(options: $options)
            } else if file.icon == "base" {
              Text(vault.source).font(fonts.code.font()).padding(Tokens.space6)
            } else {
              Reader(source: vault.source, visible: $visible).padding(.horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
        }.scrollPosition($position).frame(maxWidth: .infinity)
          .onChange(of: options) { position.scrollTo(edge: .top) }
      } else {
        Text(text(key: .choose)).frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
    .navigationTitle(vault.readOnly ? vault.name : "").navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if vault.editing {
        ToolbarItem(placement: .cancellationAction) {
          Button(text(key: .cancel)) { vault.editing = false }
        }
        ToolbarItem(placement: .bottomBar) {
          Button {
            if vault.save(draft) { vault.editing = false }
          } label: {
            Pixel("check")
          }
          .buttonStyle(.glassProminent).accessibilityLabel(text(key: .save))
        }
      } else {
        ToolbarItemGroup(placement: .bottomBar) {
          Button {
            vault.drawer = true
          } label: {
            Pixel("menu")
          }.accessibilityLabel(text(key: .files))
          Button {
            if let entry = vault.history.last {
              vault.select(entry, travel: -1)
            } else {
              vault.drawer = true
            }
          } label: {
            Pixel("arrow-left")
          }.accessibilityLabel(text(key: .back))
          Button {
            if let entry = vault.forward.last { vault.select(entry, travel: 1) }
          } label: {
            Pixel("arrow-right")
          }.disabled(vault.forward.isEmpty).accessibilityLabel(text(key: .forward))
          Button {
            searching = true
          } label: {
            Pixel("search")
          }.accessibilityLabel(text(key: .search))
          if isList {
            TaskMenus(options: $options)
          } else if vault.current != nil {
            ShareLink(item: vault.source) { Pixel("download").rotationEffect(.degrees(180)) }
              .accessibilityLabel(text(key: .share))
          }
        }
        if !vault.readOnly && vault.current != nil {
          ToolbarSpacer(.flexible, placement: .bottomBar)
          ToolbarItem(placement: .bottomBar) {
            Button {
              if isList {
                draft = ""
                adding = true
                focused = true
              } else {
                draft = vault.source
                selection = TextSelection(
                  insertionPoint: draft.range(of: visible)?.lowerBound ?? draft.startIndex)
                vault.editing = true
                focused = true
              }
            } label: {
              Pixel(isList ? "plus" : "pen")
            }
            .buttonStyle(.glassProminent).accessibilityLabel(text(key: isList ? .add : .edit))
          }
        }
      }
    }
    .sheet(isPresented: $searching) { Search() }
    .safeAreaInset(edge: .bottom) {
      if adding {
        HStack {
          Button {
            adding = false
          } label: {
            Pixel("close")
          }.accessibilityLabel(text(key: .close))
          TextField(text(key: .addTask), text: $draft).focused($focused).onSubmit(appendTask)
          Button(action: appendTask) { Pixel("plus") }.accessibilityLabel(text(key: .add))
        }.padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      }
    }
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
