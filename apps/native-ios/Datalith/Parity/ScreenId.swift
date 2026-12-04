import SwiftUI

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

/// What a screen shows: the core's view of it.
enum ScreenContent {
  /// The sidebar; `opening` while the drawer shows it, `allowsTap` false while a pan moves it.
  case sidebar(SidebarView, opening: Bool, allowsTap: () -> Bool)
  case noVault(ShellRoute)
  /// The content of the file the core shows (`DocumentView`), with what the shell lends it.
  case document(DocumentView, DocumentFrame)
  /// The search panel; `allowsTap` false while a pan moves the content.
  case search(SearchView, allowsTap: () -> Bool)
  /// A page of Settings, from the core's `SettingsView`.
  case settings(SettingsPage)
}

struct ScreenHost: View {
  let screen: ScreenId
  let content: ScreenContent
  let dispatch: (Action) -> Void

  var body: some View {
    switch screen {
    case .sidebar:
      if case .sidebar(let view, let opening, let allowsTap) = content {
        SidebarScreen(view: view, opening: opening, allowsTap: allowsTap, dispatch: dispatch)
      }
    case .noVault:
      if case .noVault(.noVault(let title, let actions)) = content {
        NoVaultScreen(title: title, actions: actions, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .empty:
      if case .document(let view, _) = content, case .empty(let hint) = view.body {
        EmptyContent(hint: hint)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .noteReading:
      // The text view carries the screen's key itself.
      if case .document(let view, let frame) = content, case .noteReading(let reader) = view.body {
        ReaderScreen(view: view, reader: reader, frame: frame, dispatch: dispatch)
      }
    case .noteEditing:
      // The text view of this editing session; a new generation is a new text view.
      if case .document(let view, let frame) = content, case .noteEditing(let start) = view.body {
        NoteSourceEditor(start: start, anchorY: frame.anchorY).id(start.generation)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .baseDefinition:
      // A Base's YAML in the same editor, on the core's session (S6).
      if case .document(let view, let frame) = content, case .baseDefinition(let start) = view.body {
        NoteSourceEditor(start: start, anchorY: frame.anchorY).id(start.generation)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .baseTable, .baseList, .baseCards, .baseKanban, .baseGraph:
      if case .document(let view, let frame) = content, case .base(let base) = view.body {
        BaseScreen(view: view, base: base, frame: frame, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .image:
      // The image viewer is the old screen's until S9.
      if case .document(_, let frame) = content {
        frame.image()
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .todo:
      if case .document(let view, let frame) = content, case .todo(let todo) = view.body {
        TodoScreen(view: view, todo: todo, frame: frame, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .search:
      if case .search(let view, let allowsTap) = content {
        SearchPanel(view: view, dispatch: dispatch, allowsTap: allowsTap)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .settingsRoot, .settingsTheme, .settingsFonts, .settingsLicences:
      // The page carries its screen's key itself.
      if case .settings(let page) = content { SettingsPageView(page: page, dispatch: dispatch) }
    }
  }
}

extension ScreenId {
  /// The screen's stable key from the catalog: its accessibility identifier.
  var key: String { Self.keys[self] ?? "" }

  private static let keys: [ScreenId: String] = Dictionary(
    uniqueKeysWithValues: catalog(locale: "en").screens.map { ($0.id, $0.key) })
}

/// No file open: the hint toward the sidebar, for the first launches.
private struct EmptyContent: View {
  let hint: String?

  var body: some View {
    ZStack {
      Theme.canvas.ignoresSafeArea()
      if let hint {
        Text(hint).themeFont(.headings, .footnote, size: 13).foregroundStyle(Theme.muted)
          .multilineTextAlignment(.center).padding(16)
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }
}

/// The first run: the logo, the title and the one action, Open folder.
private struct NoVaultScreen: View {
  let title: String
  let actions: SurfaceView
  let dispatch: (Action) -> Void

  var body: some View {
    VStack(spacing: 16) {
      Image(Logo.assetName).resizable().interpolation(.none).frame(width: 64, height: 64)
        .accessibilityHidden(true)
      Text(title).themeFont(.headings, .title2, size: 22).multilineTextAlignment(.center)
        .foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
      SurfaceHost(surface: actions, dispatch: dispatch)
        .padding(.vertical, 4)
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Theme.border))
    }
    .padding(16).frame(maxWidth: 360)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Theme.canvas.ignoresSafeArea())
  }
}

/// The sidebar: the vault's name and switcher, the tree, the toolbar. A tap opens a file or folds a
/// folder; a long press gives the row's actions, or the root's on empty space.
private struct SidebarScreen: View {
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
      SurfaceHost(surface: view.toolbar, dispatch: dispatch)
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

private struct TreeView: View {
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

private struct TreeRow: View {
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
