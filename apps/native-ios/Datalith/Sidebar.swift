import SwiftUI

struct Sidebar: View {
  @Bindable var model: AppModel
  @State private var cornerInsets = UIEdgeInsets.zero
  @State private var headerInsets = UIEdgeInsets.zero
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
        }.padding(.leading, max(12, headerInsets.left))
          .padding(.trailing, max(12, headerInsets.right))
          .padding(.vertical, 4).frame(minHeight: 48)
          .background { SidebarSafeArea(insets: $headerInsets, useMargins: true) }
          .contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityLabel("Switch vault, " + model.vaultName)
        .accessibilityIdentifier("vaultMenu")
      Divider().overlay(Theme.border)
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
      Divider().overlay(Theme.border)
      HStack(spacing: 0) {
        toolbarButton("New note", icon: "note-plus", id: "sidebarNewNote") {
          model.browserSheet = .create(parent, .note)
        }
        .highPriorityGesture(LongPressGesture().onEnded { _ in model.browserSheet = .creationTypes(parent) })
        .accessibilityAction(named: "More creation options") { model.browserSheet = .creationTypes(parent) }
        .disabled(!model.writable)
        toolbarButton("New folder", icon: "folder-plus", id: "newFolder") {
          model.browserSheet = .create(parent, .folder)
        }.disabled(!model.writable)
        toolbarButton("Rename", icon: "pen", id: "rename") {
          if let current { model.browserSheet = .rename(current) }
        }.disabled(!model.writable || current == nil)
        toolbarButton("Settings", icon: "gear", id: "settings") {
          model.settings = true
        }
      }
      .padding(.leading, cornerInsets.left)
      .padding(.trailing, cornerInsets.right)
      .background(Theme.sidebar.ignoresSafeArea(.container, edges: .bottom))
      .background { SidebarSafeArea(insets: $cornerInsets) }
      .accessibilityElement(children: .contain)
      .accessibilityIdentifier("sidebarToolbar")
    }
  }

  private var parent: String { model.path?.parentKey ?? "" }
  private var current: TreeNode? { model.path.flatMap { model.filesByPath[$0] } }

  private func toolbarButton(_ label: String, icon: String, id: String, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Pixel(icon).dynamicTypeSize(...DynamicTypeSize.xLarge)
        .frame(minWidth: 44, maxWidth: .infinity, minHeight: 44)
        .contentShape(Rectangle())
    }
    .buttonStyle(SidebarActionStyle())
    .pointerHighlight()
    .accessibilityLabel(label).accessibilityIdentifier(id)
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
    .pointerHighlight()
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

private struct SidebarActionStyle: ButtonStyle {
  @Environment(\.isEnabled) private var enabled

  func makeBody(configuration: Configuration) -> some View {
    configuration.label.foregroundStyle(Theme.muted)
      .opacity(enabled ? (configuration.isPressed ? 0.65 : 1) : 0.35)
  }
}

/// UIKit resolves the local safe area against the owning window's corners.
/// Measuring the unpadded bar keeps changes to its children out of the measurement.
private struct SidebarSafeArea: UIViewRepresentable {
  @Binding var insets: UIEdgeInsets
  var useMargins = false

  final class Marker: UIView {
    var changed: ((UIEdgeInsets) -> Void)?
    var useMargins = false
    private var last = UIEdgeInsets.zero

    override func layoutSubviews() {
      super.layoutSubviews()
      measure()
    }

    override func safeAreaInsetsDidChange() {
      super.safeAreaInsetsDidChange()
      measure()
    }

    func measure() {
      guard window != nil else { return }
      let insets: UIEdgeInsets
      if #available(iOS 26, *) {
        insets = edgeInsets(for: useMargins ? .margins(cornerAdaptation: .horizontal)
                                           : .safeArea(cornerAdaptation: .horizontal))
      } else {
        insets = safeAreaInsets
      }
      guard last != insets else { return }
      last = insets
      DispatchQueue.main.async { [weak self] in self?.changed?(insets) }
    }
  }

  func makeUIView(context: Context) -> Marker {
    let marker = Marker()
    marker.isUserInteractionEnabled = false
    return marker
  }

  func updateUIView(_ marker: Marker, context: Context) {
    marker.changed = { insets = $0 }
    marker.useMargins = useMargins
    marker.measure()
  }
}
