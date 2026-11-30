import SwiftUI

struct Sidebar: View {
  @Bindable var model: AppModel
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
  private func icon(_ node: TreeNode) -> String {
    switch node.kind {
    case .folder: return model.expanded.contains(node.path) ? "folder-open" : "folder"
    case .note: return "note"
    case .todo: return "todo"
    case .base: return "base"
    case .image: return "image"
    case .other: return "file"
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Menu {
        ForEach(model.recent) { item in
          Button {
            Task { await model.reopen(item) }
          } label: {
            Text((model.currentVaultID == item.id ? "✓ " : "") + item.name)
          }.accessibilityIdentifier("vault." + item.id)
        }
        Button("Open a folder…") { model.picker = true }.accessibilityIdentifier("chooseVault")
      } label: {
        HStack {
          Text(model.vaultName).font(Theme.pixel)
          Pixel("chevron-down")
          Spacer()
        }
        .padding(.horizontal, 16).frame(minHeight: 48)
      }.foregroundStyle(Theme.ink).accessibilityLabel("Switch vault, " + model.vaultName)
        .accessibilityIdentifier("vaultMenu")
      Divider()
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(rows(model.nodes)) { row in
              let node = row.node
              Button {
                guard allowsTap() else { return }
                if node.kind == .folder {
                  model.toggleFolder(node.path)
                } else {
                  Task { await model.navigate(node.path, via: .replace) }
                }
              } label: {
                HStack(alignment: .firstTextBaseline, spacing: 9) {
                  if node.kind == .folder {
                    Pixel(model.expanded.contains(node.path) ? "chevron-down" : "chevron-right")
                  }
                  Pixel(icon(node)).foregroundStyle(Theme.muted)
                  Text(node.name).multilineTextAlignment(.leading)
                  Spacer(minLength: 0)
                }
                .padding(.leading, CGFloat(row.depth) * 14 + (node.kind == .folder ? 12 : 32))
                .padding(.trailing, 10).padding(.vertical, 7)
                .frame(minHeight: 44).contentShape(Rectangle())
                .background(node.path == model.path ? Theme.selected : .clear)
              }.buttonStyle(.plain).id(node.path)
                .accessibilityLabel(node.name).accessibilityIdentifier("tree." + node.path)
                .accessibilityValue(
                  node.kind == .folder
                    ? (model.expanded.contains(node.path) ? "Expanded" : "Collapsed") : ""
                )
                .accessibilityAddTraits(node.path == model.path ? .isSelected : [])
            }
          }
        }
        .onAppear { if let path = model.path { proxy.scrollTo(path, anchor: .center) } }
        .onChange(of: model.path) { _, path in if let path { proxy.scrollTo(path, anchor: .center) }
        }
      }
      Divider()
      HStack {
        IconAction(icon: "note-plus", label: "New note", id: "sidebarNewNote") {}
        IconAction(icon: "folder-plus", label: "New folder", id: "newFolder") {}
        Spacer()
        IconAction(icon: "gear", label: "Settings", id: "settings") {}
      }.padding(.horizontal, 10).disabled(true)
    }
  }
}
