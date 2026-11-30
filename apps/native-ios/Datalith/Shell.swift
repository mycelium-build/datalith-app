import SwiftUI

struct Shell: View {
  @Bindable var model: AppModel
  @Environment(\.horizontalSizeClass) private var horizontalSize
  @State private var translation: CGFloat = 0
  @State private var pull: CGFloat = 0

  var body: some View {
    GeometryReader { geo in
      let wide = horizontalSize == .regular && geo.size.width >= 700
      let width = min(320, geo.size.width * 0.85)
      let dock = wide && model.docked
      let reveal = min(width, max(0, (model.drawer ? width : 0) + translation))
      ZStack(alignment: .leading) {
        HStack(spacing: 0) {
          if dock {
            sidebar(docked: true).frame(width: width)
            Divider()
          }
          content(wide: wide)
        }
        if !wide && reveal > 0 {
          Button {
            settle { model.drawer = false }
          } label: {
            Color.black.opacity(0.28 * reveal / width).ignoresSafeArea()
          }.buttonStyle(.plain).accessibilityLabel("Close sidebar").accessibilityIdentifier(
            "closeSidebar")
          sidebar(docked: false).frame(width: width).offset(x: reveal - width)
            .shadow(color: .black.opacity(0.13), radius: 8)
        }
      }
      .background {
        ShellPan(
          wide: wide, drawer: model.drawer, dockWidth: dock ? width : 0,
          drawerWidth: width, editing: model.editing, searching: model.searching,
          moved: { axis, delta in
            switch axis {
            case .drawer: translation = delta
            case .search: pull = min(78, max(0, delta))
            case .dismissSearch: break
            }
          },
          ended: { axis, delta, speed, cancelled in
            settle {
              if !cancelled {
                switch axis {
                case .drawer:
                  let initial = model.drawer ? width : 0
                  model.drawer = initial + delta + speed * 0.16 > width / 2
                case .search: if delta >= 64 { model.showSearch() }
                case .dismissSearch: if delta < -58 { model.searching = false }
                }
              }
              translation = 0
              pull = 0
            }
          })
      }
      .onChange(of: wide) { _, _ in
        translation = 0
        pull = 0
        model.drawer = false
      }
    }
  }

  private func settle(_ change: () -> Void) { withAnimation(.easeOut(duration: 0.2), change) }

  private func sidebar(docked: Bool) -> some View {
    Sidebar(model: model, allowsTap: { docked || (model.drawer && translation == 0) })
      .background(Theme.panel.ignoresSafeArea())
  }

  private func content(wide: Bool) -> some View {
    NavigationStack {
      ZStack(alignment: .top) {
        Theme.canvas.ignoresSafeArea()
        if model.searching {
          SearchPanel(model: model)
        } else if model.editing {
          NoteEditor(model: model)
        } else if model.documentKind == .note, model.path != nil {
          NoteReader(model: model).id(model.path).frame(maxWidth: 700)
        } else if model.path != nil {
          Text("Preview unavailable").foregroundStyle(Theme.muted)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        if pull > 0 && !model.searching {
          HStack {
            Pixel("search")
            Text("Search")
            Spacer()
          }
          .padding().background(Theme.panel).frame(height: pull, alignment: .bottom).clipped()
          .accessibilityHidden(true)
        }
      }
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        if model.path != nil || model.searching || !(wide && model.docked) {
          ToolbarItem(placement: .principal) {
            Text(model.searching ? "Search" : model.title).font(Theme.pixel)
              .accessibilityAddTraits(.isHeader).accessibilityIdentifier("documentTitle")
          }
        }
        if !model.editing && !model.searching && (wide || !model.drawer) {
          ToolbarItemGroup(placement: .bottomBar) {
            if wide {
              IconAction(icon: "sidebar", label: "Toggle sidebar", id: "toggleSidebar") {
                settle { model.docked.toggle() }
              }
            }
            IconAction(icon: "arrow-left", label: "Back", id: "back") {
              if let file = model.back.last { Task { await model.navigate(file, via: .back) } }
            }.disabled(model.back.isEmpty)
            IconAction(icon: "arrow-right", label: "Forward", id: "forward") {
              if let file = model.forward.last {
                Task { await model.navigate(file, via: .forward) }
              }
            }.disabled(model.forward.isEmpty)
            Spacer()
            if model.path != nil && model.documentKind == .note {
              IconAction(icon: "note-plus", label: "New note", id: "newNote") {}.disabled(true)
              IconAction(icon: "pen", label: "Rename", id: "rename") {}.disabled(true)
            }
          }
        }
      }
    }
    .disabled(model.loading)
    .accessibilityHidden(!wide && model.drawer)
    .accessibilityAction(named: "Open sidebar") {
      if wide { model.docked = true } else { model.drawer = true }
    }
    .accessibilityAction(named: "Search vault") { model.showSearch() }
  }
}
