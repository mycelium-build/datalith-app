import SwiftUI

struct Drawer: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var picking: Bool
  @Binding var settings: Bool
  @State private var kind: TextKey = .newNote
  @State private var switching = false
  @State private var importAfterDismiss = false
  @State private var creating = false
  @State private var name = ""

  private func rows(_ parent: String) -> [Entry] {
    vault.entries.filter { $0.parent == parent }.flatMap { item in
      [item] + (vault.expanded.contains(item.path) ? rows(item.path) : [])
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(text(key: .files)).font(fonts.heading()).padding(.vertical, Tokens.space6)
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach(rows(""), id: \.path) { item in
            let open = vault.expanded.contains(item.path)
            let selected = item == vault.current
            Button {
              if item.folder {
                if open {
                  vault.expanded.remove(item.path)
                } else {
                  vault.expanded.insert(item.path)
                }
              } else {
                vault.select(item)
              }
            } label: {
              HStack(spacing: Tokens.space3) {
                Pixel(open ? "folder-open" : item.icon).foregroundStyle(
                  Color(rgba: colors.textLink))
                Text(item.title).foregroundStyle(
                  Color(rgba: selected ? colors.textLink : colors.text))
                Spacer()
                if item.folder {
                  Pixel(open ? "chevron-down" : "chevron-right", Tokens.iconSm).foregroundStyle(
                    .tint)
                }
              }.padding(.leading, CGFloat(item.path.filter { $0 == "/" }.count) * Tokens.iconMd)
                .padding(.horizontal, Tokens.space3).frame(
                  minHeight: Tokens.space12 + Tokens.space1
                )
                .background(selected ? Color(rgba: colors.selection) : .clear).contentShape(
                  Rectangle())
            }.disabled(!item.folder && !item.readable)
          }
        }
      }
      Divider()
      HStack(spacing: 0) {
        Button {
          switching = true
        } label: {
          HStack {
            Pixel("folder").foregroundStyle(.tint)
            Text(vault.name).fixedSize(horizontal: false, vertical: true)
            Spacer()
            VStack {
              Pixel("chevron-up", Tokens.iconSm)
              Pixel("chevron-down", Tokens.iconSm)
            }.foregroundStyle(.tint)
          }.frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
        }
        Menu {
          ForEach([TextKey.newNote, .newFolder, .newTasks, .newBase], id: \.self) { key in
            Button {
              kind = key
              name = ""
              creating = true
            } label: {
              Label {
                Text(text(key: key))
              } icon: {
                Pixel(
                  key == .newFolder
                    ? "folder" : key == .newBase ? "base" : key == .newTasks ? "todo" : "note"
                ).image
              }
            }
          }
        } label: {
          Pixel("plus").frame(width: Tokens.rowIos, height: Tokens.rowIos)
        }
        .menuOrder(.fixed).disabled(vault.readOnly).accessibilityLabel(text(key: .create))
        Button {
          settings = true
        } label: {
          Pixel("gear").frame(width: Tokens.rowIos, height: Tokens.rowIos)
        }
        .accessibilityLabel(text(key: .settings))
      }.padding(.vertical, Tokens.space2)
    }.padding(.horizontal, Tokens.space4).background(Color(rgba: colors.surface).ignoresSafeArea())
      .font(fonts.interface.font()).buttonStyle(.plain)
      .sheet(
        isPresented: $switching,
        onDismiss: {
          if importAfterDismiss {
            importAfterDismiss = false
            picking = true
          }
        }
      ) {
        NavigationStack {
          VaultChooser {
            importAfterDismiss = true
            switching = false
          }
          .navigationTitle(text(key: .vaults)).navigationBarTitleDisplayMode(.inline)
          .toolbar {
            ToolbarItem(placement: .cancellationAction) {
              Button {
                switching = false
              } label: {
                Pixel("close")
              }.accessibilityLabel(text(key: .close))
            }
            ToolbarItem(placement: .primaryAction) {
              Button(text(key: .home)) {
                switching = false
                vault.close()
              }
            }
          }
        }.presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
      }
      .alert(text(key: kind), isPresented: $creating) {
        TextField(text(key: .name), text: $name)
        Button(text(key: .create)) { vault.create(kind, name: name) }.disabled(
          childName(kind: kind, input: name) == nil)
        Button(text(key: .cancel), role: .cancel) {}
      }
  }
}

struct SlidingDrawer: View {
  @Environment(Vault.self) var vault
  @Environment(\.accessibilityReduceMotion) var reduceMotion
  @Binding var picking: Bool
  @Binding var settings: Bool
  @State private var translation: CGFloat?

  var body: some View {
    GeometryReader { geo in
      let width = min(geo.size.width * 0.86, Tokens.measure / 2)
      let start = vault.drawer ? width : 0
      let position = min(width, max(0, start + (translation ?? 0)))
      let fade = reduceMotion && translation == nil
      ZStack(alignment: .leading) {
        Group {
          if vault.name.isEmpty {
            VaultChooser(home: true) { picking = true }
          } else {
            NavigationStack { Document().id(vault.current?.path) }
          }
        }.accessibilityHidden(vault.drawer)
        Color(rgba: palette(dark: false).text).opacity(0.35 * position / width).ignoresSafeArea()
          .onTapGesture { vault.drawer = false }.accessibilityHidden(true)
        Group {
          if vault.name.isEmpty {
            VaultChooser { picking = true }
          } else {
            Drawer(picking: $picking, settings: $settings)
          }
        }
        .frame(width: width)
        .offset(x: fade ? 0 : position - width)
        .opacity(fade && !vault.drawer ? 0 : 1)
        .allowsHitTesting(vault.drawer)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(vault.drawer ? .isModal : [])
        .accessibilityHidden(!vault.drawer)
        .accessibilityAction(.escape) { vault.drawer = false }
      }
      .animation(translation == nil ? .smooth : nil, value: vault.drawer)
      .simultaneousGesture(
        DragGesture().onChanged { drag in
          guard !vault.editing, vault.drawer || drag.startLocation.x < Tokens.space6,
            abs(drag.translation.width) > abs(drag.translation.height)
          else { return }
          translation = drag.translation.width
        }.onEnded { drag in
          guard translation != nil else { return }
          withAnimation(.smooth) {
            vault.drawer = start + drag.predictedEndTranslation.width > width / 2
            translation = nil
          }
        })
    }
  }
}
