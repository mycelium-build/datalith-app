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
          .accessibilityIdentifier("sidebarTree")
          .task(id: Reveal(path: model.path, width: viewportWidth)) {
            guard let path = model.path else { return }
            model.revealParent(of: path)
            await Task.yield()
            if !Task.isCancelled { proxy.scrollTo(path, anchor: .center) }
          }
        }.id(model.currentVaultID)
      }

      Divider().overlay(Theme.border)
      SidebarToolbar(model: model)
        .padding(.leading, cornerInsets.left)
        .padding(.trailing, cornerInsets.right)
        .frame(height: 48)
        .background(Theme.sidebar.ignoresSafeArea(.container, edges: .bottom))
        .background { SidebarSafeArea(insets: $cornerInsets) }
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

private struct SidebarToolbar: UIViewRepresentable {
  let model: AppModel
  @Environment(\.themeRevision) private var revision

  final class Bar: UIToolbar {
    var revision: Int?
    var moreCreationOptions: (() -> Void)?

    @objc func heldNewNote(_ gesture: UILongPressGestureRecognizer) {
      if gesture.state == .began { moreCreationOptions?() }
    }
  }

  func makeUIView(context: Context) -> Bar {
    let bar = Bar()
    bar.accessibilityIdentifier = "sidebarToolbar"
    func parent() -> String { model.path?.parentKey ?? "" }
    // A native button with explicit dimensions keeps its full hit area even in
    // UIKit's compact toolbar metrics on the Duo cover display.
    func button(_ icon: String, label: String, id: String, action: @escaping () -> Void) -> UIButton {
      var config = UIButton.Configuration.plain()
      config.image = Theme.barGlyph(icon)
      let button = UIButton(configuration: config, primaryAction: UIAction { _ in action() })
      button.accessibilityLabel = label
      button.accessibilityIdentifier = id
      button.widthAnchor.constraint(equalToConstant: 44).isActive = true
      button.heightAnchor.constraint(equalToConstant: 44).isActive = true
      return button
    }
    let note = button("note-plus", label: "New note", id: "sidebarNewNote") {
      model.browserSheet = .create(parent(), .note)
    }
    bar.moreCreationOptions = {
      guard model.writable else { return }
      model.browserSheet = .creationTypes(parent())
    }
    note.addGestureRecognizer(UILongPressGestureRecognizer(target: bar, action: #selector(Bar.heldNewNote)))
    note.accessibilityCustomActions = [UIAccessibilityCustomAction(name: "More creation options") { [weak bar] _ in
      bar?.moreCreationOptions?()
      return true
    }]
    let folder = button("folder-plus", label: "New folder", id: "newFolder") {
      model.browserSheet = .create(parent(), .folder)
    }
    let rename = button("pen", label: "Rename", id: "rename") {
      if let path = model.path, let current = model.filesByPath[path] { model.browserSheet = .rename(current) }
    }
    let settings = button("settings-gear", label: "Settings", id: "settings") { model.settings = true }
    var items = [UIBarButtonItem]()
    for control in [note, folder, rename, settings] {
      if !items.isEmpty { items.append(.flexibleSpace()) }
      let item = UIBarButtonItem(customView: control)
      if #available(iOS 26, *) { item.hidesSharedBackground = true }
      items.append(item)
    }
    bar.items = items
    return bar
  }

  func updateUIView(_ bar: Bar, context: Context) {
    guard let items = bar.items else { return }
    (items[0].customView as? UIButton)?.isEnabled = model.writable
    (items[2].customView as? UIButton)?.isEnabled = model.writable
    (items[4].customView as? UIButton)?.isEnabled = model.writable && model.path.flatMap { model.filesByPath[$0] } != nil
    if bar.revision != revision {
      bar.revision = revision
      Theme.style(bar, surface: UIColor(Theme.sidebar))
    }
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
