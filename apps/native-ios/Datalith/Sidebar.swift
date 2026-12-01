import SwiftUI

struct Sidebar: View {
  @Bindable var model: AppModel
  let viewportWidth: CGFloat
  let allowsTap: () -> Bool

  struct Row: Identifiable {
    let node: TreeNode
    let depth: Int
    var id: String { node.path }
  }
  private func rows(_ nodes: [TreeNode], depth: Int = 0) -> [Row] {
    nodes.flatMap { node in
      [Row(node: node, depth: depth)]
        + (model.expanded.contains(node.path) ? rows(node.children, depth: depth + 1) : [])
    }
  }

  private func actions(_ node: TreeNode?) {
    guard node != nil || model.writable else { return }
    UIImpactFeedbackGenerator(style: .light).impactOccurred()
    model.browserSheet = .actions(node)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Button {
        model.browserSheet = .vaults
      } label: {
        HStack {
          Text(model.vaultName).themeFont(.headings, .headline, size: 20).lineLimit(nil)
            .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
          Pixel("chevron-down")
          Spacer(minLength: 0)
        }.padding(.horizontal, 12).padding(.vertical, 4).frame(minHeight: 48)
      }.buttonStyle(.plain).accessibilityLabel("Switch vault, " + model.vaultName)
        .accessibilityIdentifier("vaultMenu")
      Divider()
      GeometryReader { geo in
        ScrollViewReader { proxy in
          ScrollView {
            VStack(alignment: .leading, spacing: 0) {
              LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(rows(model.nodes)) { row in
                  treeRow(row).id(row.id)
                }
              }
              if model.nodes.isEmpty { Text("No files").foregroundStyle(Theme.muted).padding() }
              Color.clear.frame(minHeight: 44).contentShape(Rectangle())
                .onLongPressGesture { actions(nil) }
                .accessibilityHidden(!model.writable)
                .accessibilityLabel("Tree background")
                .accessibilityAction(named: "New item") { actions(nil) }
            }.frame(minHeight: geo.size.height, alignment: .top)
          }
          .task(id: Reveal(path: model.path, width: viewportWidth)) {
            guard let path = model.path else { return }
            model.revealParent(of: path)
            await Task.yield()
            if !Task.isCancelled { proxy.scrollTo(path, anchor: .center) }
          }
        }.id(model.currentVaultID)
      }
      Divider()
      HStack {
        if model.writable {
          IconAction(icon: "note-plus", label: "New note", id: "sidebarNewNote") {
            model.browserSheet = .create(model.path?.parentKey ?? "", .note)
          }
          IconAction(icon: "folder-plus", label: "New folder", id: "newFolder") {
            model.browserSheet = .create("", .folder)
          }
        }
        Spacer()
        IconAction(icon: "gear", label: "Settings", id: "settings") {
          model.settings = true
        }
      }.padding(.horizontal, 10)
    }
  }

  private struct Reveal: Equatable {
    let path: String?
    let width: CGFloat
  }

  private func treeRow(_ row: Row) -> some View {
    let node = row.node
    let folder = node.kind == .folder
    let expanded = model.expanded.contains(node.path)
    func open() {
      guard allowsTap() else { return }
      if folder {
        model.toggleFolder(node.path)
      } else {
        Task { await model.navigate(node.path, via: .replace) }
      }
    }
    return HStack(alignment: .firstTextBaseline, spacing: 8) {
      Pixel(folder && expanded ? "folder-open" : node.icon).foregroundStyle(Theme.sidebarInk)
      Text(node.name).foregroundStyle(Theme.sidebarInk).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
      Spacer(minLength: 0)
    }
    .padding(.leading, CGFloat(row.depth) * 16 + 12)
    .padding(.trailing, 10).padding(.vertical, 7)
    .frame(minHeight: 44).contentShape(Rectangle())
    .background(node.path == model.path ? Theme.selected : .clear)
    .gesture(
      LongPressGesture().exclusively(before: TapGesture()).onEnded { gesture in
        switch gesture {
        case .first: actions(node)
        case .second: open()
        }
      }
    )
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(folder ? node.name + (expanded ? ", expanded" : ", collapsed") : node.name)
    .accessibilityAddTraits(.isButton)
    .accessibilityAddTraits(node.path == model.path ? .isSelected : [])
    .accessibilityIdentifier("tree." + node.path)
    .accessibilityAction { open() }
    .accessibilityAction(named: "Actions") { actions(node) }
  }
}
