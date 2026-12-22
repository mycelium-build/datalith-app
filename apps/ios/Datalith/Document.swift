import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @State private var draft = ""
  @State private var editing = false
  @State private var adding = false
  @State private var searching = false
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }

  var body: some View {
    Group {
      if editing {
        TextEditor(text: $draft).font(fonts.code.font()).padding(.horizontal, Tokens.space4)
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
              Reader(source: vault.source).padding(.horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
        }.frame(maxWidth: .infinity)
      } else {
        Text(text(key: .choose)).frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
    .navigationTitle(vault.readOnly ? vault.name : "").navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if editing {
        ToolbarItem(placement: .cancellationAction) {
          Button(text(key: .cancel)) { editing = false }
        }
        ToolbarItem(placement: .confirmationAction) {
          Button(text(key: .save)) { if vault.save(draft) { editing = false } }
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
              } else {
                draft = vault.source
                editing = true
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
    .alert(text(key: .addTask), isPresented: $adding) {
      TextField(text(key: .description), text: $draft)
      Button(text(key: .add)) { vault.save(addTask(source: vault.source, input: draft)) }
      Button(text(key: .cancel), role: .cancel) {}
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
