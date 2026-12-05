import SwiftUI

/// The sidebar: the vault's name and switcher, the tree, the toolbar. A tap opens a file or folds a
/// folder; a long press gives the row's actions, or the root's on empty space.
struct Sidebar: View {
  let view: SidebarView
  let opening: Bool
  let allowsTap: () -> Bool
  let dispatch: (Action) -> Void
  @State private var headerInsets = UIEdgeInsets.zero
  @State private var cornerInsets = UIEdgeInsets.zero

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        // The name and its badge on one line when they fit; else the badge goes under a name of
        // at most two lines, which shrinks rather than run out of the header (largest text).
        ViewThatFits(in: .horizontal) {
          HStack(spacing: 8) {
            name.fixedSize()
            badge
          }
          VStack(alignment: .leading, spacing: 4) {
            name.lineLimit(2).minimumScaleFactor(0.5)
              .fixedSize(horizontal: false, vertical: true)
            badge
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        SurfaceHost(surface: view.header, dispatch: dispatch)
      }
      .padding(.leading, max(12, headerInsets.left)).padding(.trailing, max(4, headerInsets.right))
      .padding(.vertical, 6).frame(minHeight: 48)
      .background { SidebarSafeArea(insets: $headerInsets, useMargins: true) }
      Divider().overlay(Theme.border)
      if let hint = view.emptyHint {
        Text(hint).foregroundStyle(Theme.muted).padding()
      }
      TreeView(
        rows: view.rows, longPress: view.rowLongPress, opening: opening, allowsTap: allowsTap,
        dispatch: dispatch)
      Divider().overlay(Theme.border)
      SidebarToolbar(surface: view.toolbar, dispatch: dispatch)
        .padding(.leading, cornerInsets.left).padding(.trailing, cornerInsets.right)
        .frame(height: 48)
        .background(Theme.sidebar.ignoresSafeArea(.container, edges: .bottom))
        .background { SidebarSafeArea(insets: $cornerInsets) }
    }
    .background(Theme.sidebar.ignoresSafeArea())
    .accessibilityElement(children: .contain)
    .accessibilityIdentifier("sidebar")
  }

  private var name: some View {
    Text(view.vaultName).themeFont(.headings, .headline, size: 20)
      .foregroundStyle(Theme.sidebarInk).multilineTextAlignment(.leading)
      .accessibilityAddTraits(.isHeader)
      // The name does what the header's item beside it does (the vault switcher).
      .contentShape(Rectangle())
      .onTapGesture {
        if let item = view.header.items.first, item.enabled {
          dispatch(.command(id: item.command))
        }
      }
  }

  @ViewBuilder private var badge: some View {
    if let readOnly = view.readOnly {
      Text(readOnly).font(.caption).foregroundStyle(Theme.muted)
        .padding(.horizontal, 8).padding(.vertical, 2)
        .background(Theme.border, in: Capsule())
        .fixedSize()
    }
  }
}

struct TreeView: View {
  let rows: [FileRow]
  /// The name of a row's long press, for `VoiceOver`.
  let longPress: String
  let opening: Bool
  let allowsTap: () -> Bool
  let dispatch: (Action) -> Void

  var body: some View {
    GeometryReader { geo in
      ScrollViewReader { proxy in
        ScrollView {
          VStack(alignment: .leading, spacing: 0) {
            LazyVStack(alignment: .leading, spacing: 0) {
              ForEach(rows, id: \.path) { row in
                TreeRow(row: row, longPress: longPress, allowsTap: allowsTap, dispatch: dispatch)
                  .id(row.path)
              }
            }
            // The tree's empty space: a long press offers the new items at the root.
            Color.clear.frame(maxWidth: .infinity, minHeight: 44).contentShape(Rectangle())
              .onLongPressGesture {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                dispatch(.emptyTreeLongPressed)
              }
              .accessibilityHidden(true)
          }.frame(minHeight: geo.size.height, alignment: .top)
        }
        .accessibilityIdentifier("sidebar.tree")
        // An opening drawer, and a new current file, show the current row.
        .task(id: Reveal(selected: rows.first(where: \.selected)?.path, opening: opening)) {
          guard opening, let selected = rows.first(where: \.selected)?.path else { return }
          await Task.yield()
          if !Task.isCancelled { proxy.scrollTo(selected, anchor: .center) }
        }
      }
    }
  }

  private struct Reveal: Equatable {
    let selected: String?
    let opening: Bool
  }
}

struct TreeRow: View {
  let row: FileRow
  let longPress: String
  let allowsTap: () -> Bool
  let dispatch: (Action) -> Void

  private func open() {
    guard allowsTap() else { return }
    dispatch(row.kind == .folder ? .folderToggled(path: row.path) : .fileOpened(path: row.path))
  }

  private func hold() {
    UIImpactFeedbackGenerator(style: .light).impactOccurred()
    dispatch(.rowLongPressed(path: row.path))
  }

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: 8) {
      Pixel(row.icon.assetName).foregroundStyle(Theme.sidebarInk)
      Text(row.name).foregroundStyle(Theme.sidebarInk).multilineTextAlignment(.leading)
        .fixedSize(horizontal: false, vertical: true)
      Spacer(minLength: 0)
    }
    .padding(.leading, CGFloat(row.depth) * 16 + 12)
    .padding(.trailing, 10).padding(.vertical, 7)
    .frame(minHeight: 44).contentShape(Rectangle())
    .background(row.selected ? Theme.selected : .clear)
    .pointerHighlight()
    .gesture(
      LongPressGesture().exclusively(before: TapGesture()).onEnded { gesture in
        switch gesture {
        case .first: hold()
        case .second: open()
        }
      }
    )
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(row.name)
    .accessibilityAddTraits(.isButton)
    .accessibilityAddTraits(row.selected ? .isSelected : [])
    .accessibilityIdentifier(row.path)
    .accessibilityAction { open() }
    .accessibilityAction(named: Text(longPress)) { hold() }
  }
}

/// UIKit resolves the local safe area against the owning window's corners (the Duo's rounded
/// corners and hinge). Measuring the unpadded bar keeps changes to its children out of it.
struct SidebarSafeArea: UIViewRepresentable {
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
        insets = edgeInsets(
          for: useMargins
            ? .margins(cornerAdaptation: .horizontal) : .safeArea(cornerAdaptation: .horizontal))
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

/// The toolbar under the tree, within thumb reach: a system toolbar of the core's items (New note,
/// New folder, Rename, Settings), as the native app's. An item with a long press (New note's other
/// new items) offers it on the button and as a `VoiceOver` action of the core's name.
struct SidebarToolbar: UIViewRepresentable {
  let surface: SurfaceView
  let dispatch: (Action) -> Void
  @Environment(\.themeRevision) private var revision

  final class Bar: UIToolbar {
    var revision: Int?
    var shown: SurfaceView?
    var dispatch: (Action) -> Void = { _ in }
    /// The commands of the buttons with a long press, by the gesture.
    var holds: [UILongPressGestureRecognizer: CommandId] = [:]

    @objc func held(_ gesture: UILongPressGestureRecognizer) {
      guard gesture.state == .began, let command = holds[gesture] else { return }
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
      dispatch(.commandLongPressed(id: command))
    }
  }

  func makeUIView(context: Context) -> Bar { Bar() }

  func updateUIView(_ bar: Bar, context: Context) {
    bar.dispatch = dispatch
    if bar.shown != surface {
      bar.shown = surface
      bar.accessibilityIdentifier = surface.surface.key
      bar.holds = [:]
      var items: [UIBarButtonItem] = []
      for item in surface.items {
        if !items.isEmpty { items.append(.flexibleSpace()) }
        let entry = UIBarButtonItem(customView: button(item, bar: bar))
        // The toolbar keeps a custom view enabled as its item is.
        entry.isEnabled = item.enabled
        if #available(iOS 26, *) { entry.hidesSharedBackground = true }
        items.append(entry)
      }
      bar.items = items
    }
    if bar.revision != revision {
      bar.revision = revision
      Theme.style(bar, surface: UIColor(Theme.sidebar))
    }
  }

  /// A native button with explicit dimensions keeps its full hit area even in UIKit's compact
  /// toolbar metrics on the Duo's cover display.
  private func button(_ item: Item, bar: Bar) -> UIButton {
    var config = UIButton.Configuration.plain()
    config.image = Theme.barGlyph(item.icon.assetName)
    let dispatch = dispatch
    let button = UIButton(configuration: config, primaryAction: UIAction { _ in
      dispatch(.command(id: item.command))
    })
    button.isEnabled = item.enabled
    button.accessibilityLabel = item.label
    button.accessibilityIdentifier = item.key
    button.widthAnchor.constraint(equalToConstant: 44).isActive = true
    button.heightAnchor.constraint(equalToConstant: 44).isActive = true
    if let name = item.longPress, item.enabled {
      let hold = UILongPressGestureRecognizer(target: bar, action: #selector(Bar.held(_:)))
      bar.holds[hold] = item.command
      button.addGestureRecognizer(hold)
      button.accessibilityCustomActions = [
        UIAccessibilityCustomAction(name: name) { _ in
          dispatch(.commandLongPressed(id: item.command))
          return true
        }
      ]
    }
    return button
  }
}
