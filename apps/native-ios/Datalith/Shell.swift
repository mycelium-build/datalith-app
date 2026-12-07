import SafariServices
import SwiftUI

struct Shell: View {
  @Bindable var model: AppModel
  @Environment(\.horizontalSizeClass) private var horizontalSize
  @Environment(\.displayScale) private var displayScale
  @State private var translation: CGFloat = 0
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var fold: FoldState = Shell.injectedFold ?? .unavailable
  /// Where the software keyboard starts, in global coordinates; nil while it is down.
  @State private var keyboardTop: CGFloat?
  @State private var pull: CGFloat = 0
  @Environment(\.colorScheme) private var scheme
  private let core = Core.shared

  var body: some View {
    GeometryReader { geo in
      let insets = geo.safeAreaInsets
      let layout = PaneLayout(
        size: geo.size,
        window: CGSize(width: geo.size.width + insets.leading + insets.trailing,
                       height: geo.size.height + insets.top + insets.bottom),
        origin: CGPoint(x: -insets.leading, y: -insets.top),
        rem: rem, hidden: !model.docked,
        // Editing keeps the lower half of a tabletop for its keys, with a hardware keyboard too.
        typing: keyboardTop != nil || model.editing,
        keyboardTop: keyboardTop.map { $0 - geo.frame(in: .global).minY },
        editorBar: model.editing, fold: fold, division: division(in: geo),
        // The parity walk sets the layout class, whatever the window.
        columns: AppModel.walking && core.store.shell.layout == .wide)
      let wide = layout.wide
      let width = layout.sidebar.width
      let reveal = model.settings ? 0 : min(width, max(0, (model.drawer ? width : 0) + translation))
      ZStack(alignment: .topLeading) {
        contentPane(layout: layout)
          .environment(\.presentsInPane, layout.presentationPane != nil)
          .environment(\.keyboardBarInPane, layout.posture == .tabletop)
          .frame(width: layout.content.width, height: layout.content.height)
          .offset(x: layout.content.minX, y: layout.content.minY)
        if wide, !layout.sidebar.isEmpty {
          sidebar(docked: true, viewportWidth: geo.size.width)
            .overlay(alignment: .trailing) {
              if layout.posture == .columns { Theme.border.frame(width: 1 / displayScale) }
            }
            .frame(width: width, height: layout.sidebar.height)
            .offset(x: layout.sidebar.minX, y: layout.sidebar.minY)
            .transition(.move(edge: layout.posture == .tabletop ? .bottom : .leading))
        }
        if let bar = layout.keyboardBar {
          // Tabletop: the editor's keys on the lower half, right above the keyboard.
          PaneKeyboardBar().frame(width: bar.width, height: bar.height)
            .offset(x: bar.minX, y: bar.minY)
        }
        if !wide {
          if reveal > 0 {
            Color(uiColor: Theme.overlay)
              .opacity(reveal / width)
              .ignoresSafeArea(.container)
              .allowsHitTesting(false)
            Button { // parity-allow: drawer-scrim
              settle { model.drawer = false }
            } label: {
              Color.clear.contentShape(Rectangle())
            }
            .frame(width: geo.size.width - reveal)
            .ignoresSafeArea(.container, edges: .vertical)
            .offset(x: reveal)
            .buttonStyle(.plain)
            .accessibilityLabel(Words.shell.closeSidebar).accessibilityIdentifier("closeSidebar")
            sidebar(docked: false, viewportWidth: geo.size.width).frame(width: width)
              .offset(x: reveal - width)
              .transition(.move(edge: .leading))
          }
        }
      }
      .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
      .disabled(layout.presentationPane != nil && (
        model.coreSheet || model.paneSharedFile != nil || model.safariURL != nil))
      .paneSheetHost(frame: layout.presentationPane)
      .background {
        ShellPan(
          blocked: model.settings || model.coreSheet || model.paneSharedFile != nil || model.picker,
          wide: wide, drawer: model.drawer,
          collapsible: layout.hideable, docked: !layout.sidebar.isEmpty,
          sidebarFrame: layout.sidebar, foldChanged: { if Shell.injectedFold == nil { fold = $0 } },
          drawerWidth: width, editing: model.editing || model.todoFocus.typing || cellOpen,
          searching: model.searching,
          rowTouchMoved: { model.rowTouchMoved = $0 },
          moved: { axis, delta in
            switch axis {
            case .drawer:
              translation = delta
            case .dock: break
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
                case .dock:
                  // As the content bar's toggle: a swipe right shows the collapsed sidebar, a
                  // swipe left over it collapses it.
                  let reach = delta + speed * 0.16
                  if layout.sidebar.isEmpty ? reach > 60 : reach < -60 {
                    model.dispatch(.command(id: .sidebarToggle))
                  }
                case .search: if delta >= 64 { model.showSearch() }
                case .dismissSearch: if delta < -58 { model.searching = false }
                }
              }
              translation = 0
              pull = 0
            }
          })
      }
      .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: layout.posture)
      .onChange(of: wide, initial: true) { _, wide in
        translation = 0
        pull = 0
        // Wide layouts dock the sidebar; the core closes the drawer.
        if !AppModel.walking { core.dispatch(.layoutChanged(class: wide ? .wide : .compact)) }
      }
      .onChange(of: scheme, initial: true) { _, scheme in
        // Under System the device's appearance shows through (`ThemeView.followsSystem`); a
        // forced one hides it, and the core ignores it then.
        if Theme.view.followsSystem { core.dispatch(.systemAppearanceChanged(dark: scheme == .dark)) }
      }
    }
    .onReceive(NotificationCenter.default.publisher(
      for: UIResponder.keyboardWillChangeFrameNotification)) { event in
      guard let frame = event.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else {
        return
      }
      let screen = UIScreen.main.bounds
      keyboardTop = frame.minY < screen.maxY && frame.height > 0 ? frame.minY : nil
    }
    .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) {
      _ in keyboardTop = nil
    }
    .appAppearance().environment(model)
  }

  /// The body text size at the current Dynamic Type size: how many columns fit.
  private var rem: CGFloat {
    UIFont.preferredFont(
      forTextStyle: .body,
      compatibleWith: UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(size))
    ).pointSize
  }

  /// A posture given at launch (debug builds, UI tests): `-DatalithFold partial|flat|closed`. The
  /// simulator has no hinge; half open with no division, the fold runs across the middle of the
  /// window's longer side.
  static let injectedFold: FoldState? = {
    #if DEBUG
      switch AppModel.argument("-datalithfold") {
      case "partial": return .partial
      case "flat": return .flat
      case "closed": return .closed
      default: return nil
      }
    #else
      nil
    #endif
  }()

  private func division(in geometry: GeometryProxy) -> CGRect? {
    guard #available(iOS 27.1, *), fold != .closed, Shell.injectedFold == nil else { return nil }
    // A flat hinge may be classified as an inactive division. It still
    // separates our panes. On single-display devices there is no such region.
    return geometry.reservedRegions(kind: .division, options: [.includeInactive],
                                    layoutDirectionBehavior: .fixed).first?.frame
  }

  private func contentPane(layout: PaneLayout) -> some View {
    content(layout: layout)
      .paneSheet(item: $model.paneSharedFile) { file in
        ActivitySheet(file: file) { model.paneSharedFile = nil }
      }
      .paneSheet(isPresented: settingsPresentation(onPad: true)) {
        NavigationStack(path: Binding(
          get: { Array(model.settingsPages.dropFirst()) }, set: { model.settingsPages = [.root] + $0 })
        ) {
          settingsScreen(.root)
            .navigationDestination(for: SettingsPageId.self) { settingsScreen($0) }
        }.appAppearance().presentationSizing(.form)
      }
      .paneSheet(
        isPresented: $model.coreSheet,
        onDismiss: {
          model.sheetShown = false
          if model.pickAfterSheet {
            model.pickAfterSheet = false
            model.picker = true
          }
          if let shared = model.shareAfterSheet {
            model.shareAfterSheet = nil
            model.paneSharedFile = shared
          }
          // The editor the sheet covered takes the keyboard back.
          switch core.store.document.body {
          case .noteEditing(let start), .baseDefinition(let start):
            if start.focus { core.editor?.view?.becomeFirstResponder() }
          default: break
          }
        }
      ) {
        if let sheet = model.sheet {
          SheetHost(sheet: sheet, toasts: core.store.shell.toasts, dispatch: model.dispatch)
            .onAppear { model.sheetShown = true }
        }
      }
      .paneSheet(
        isPresented: Binding(
          get: { model.safariURL != nil }, set: { if !$0 { model.safariURL = nil } })
      ) {
        if let url = model.safariURL { SafariPage(url: url).ignoresSafeArea() }
      }

  }

  /// Settings in a pane sheet on iPad; on iPhone they are pushed over the content.
  private func settingsPresentation(onPad: Bool) -> Binding<Bool> {
    Binding(get: { (UIDevice.current.userInterfaceIdiom == .pad) == onPad && model.settings },
            set: { if !$0, (UIDevice.current.userInterfaceIdiom == .pad) == onPad { model.settingsPages = [] } })
  }

  /// A page of Settings, from the core's `SettingsView`.
  @ViewBuilder private func settingsScreen(_ page: SettingsPageId) -> some View {
    if let shown = core.store.settings.pages.first(where: { $0.page == page }) {
      let screen: ScreenId =
        switch page {
        case .root: .settingsRoot
        case .theme: .settingsTheme
        case .fonts: .settingsFonts
        case .licences: .settingsLicences
        }
      ScreenHost(screen: screen, content: .settings(shown), dispatch: model.dispatch)
        .fileImporter(isPresented: $model.themePicking, allowedContentTypes: [.json]) { result in
          if case .success(let url) = result { themePicked(url) }
        }
        .fileDialogDefaultDirectory(core.platform.openFolder)
    }
  }

  /// The theme file the picker gave, read (a provider may need to download it) and handed to the
  /// core (`Effect.pickThemeFile`).
  private func themePicked(_ url: URL) {
    Task {
      let bytes = await Task.detached(priority: .userInitiated) { () -> Data in
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        var data = Data()
        var error: NSError?
        NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &error) { local in
          data = (try? Data(contentsOf: local)) ?? Data()
        }
        return data
      }.value
      core.dispatch(.themeFilePicked(name: url.lastPathComponent, bytes: bytes))
    }
  }

  /// The core's content bar. Where the posture pins the sidebar to its half (book, tabletop),
  /// there is no sidebar toggle: the sidebar cannot be hidden there.
  private func contentBar(_ layout: PaneLayout) -> SurfaceView {
    var bar = core.store.bars.bar
    if !layout.hideable { bar.items.removeAll { $0.command == .sidebarToggle } }
    return bar
  }

  private func settle(_ change: () -> Void) { withAnimation(.easeOut(duration: 0.2), change) }

  private func sidebar(docked: Bool, viewportWidth: CGFloat) -> some View {
    ScreenHost(
      screen: .sidebar,
      content: .sidebar(
        core.store.sidebar, opening: docked || model.drawer,
        allowsTap: { !model.rowTouchMoved && (docked || (model.drawer && translation == 0)) }),
      dispatch: model.dispatch
    )
  }

  private var documentTitle: some View {
    Text(model.searching ? Words.shell.searchTitle : core.store.document.title)
      .themeFont(.headings, .headline, size: 20, face: !model.searching && showsImage ? .pixeloid : nil)
      .accessibilityAddTraits(.isHeader).accessibilityIdentifier("documentTitle")
  }

  /// The content is an image.
  private var showsImage: Bool {
    if case .image = core.store.document.body { return true }
    return false
  }

  /// What the core's content screens borrow from these screens until their slices.
  private var frame: DocumentFrame {
    let model = model
    let visit = core.store.document.visit
    return DocumentFrame(
      loadImage: { file in await Pictures.thumbnail(file, side: 1400) },
      position: { model.position(of: $0) },
      report: { model.report($0, $1) },
      anchor: { model.editorAnchorY = $0 },
      anchorY: model.editorAnchorY,
      todoFocus: model.todoFocus,
      touchMoved: { model.rowTouchMoved },
      cover: { file in await Pictures.thumbnail(file, side: 720) },
      graph: { session in
        AnyView(GraphHost(session: session, dispatch: model.dispatch) { model.report(visit, $0) })
      },
      image: {
        AnyView(Group {
          if core.store.document.visit == visit, let path = core.store.document.path,
            case .image(let unavailable) = core.store.document.body
          {
            ImageViewer(path: path, unavailable: unavailable).id(visit)
          }
        })
      })
  }

  /// A cell of the Base shown is being edited.
  private var cellOpen: Bool {
    if case .base(let base) = core.store.document.body { return base.cell != nil }
    return false
  }

  private func content(layout: PaneLayout) -> some View {
    let wide = layout.wide
    return
    NavigationStack(path: Binding(
      get: { UIDevice.current.userInterfaceIdiom == .pad ? [] : model.settingsPages },
      set: { if UIDevice.current.userInterfaceIdiom != .pad { model.settingsPages = $0 } })
    ) {
      ZStack(alignment: .top) {
        Theme.canvas.ignoresSafeArea()
        if model.searching {
          ScreenHost(
            screen: .search, content: .search(core.store.search, allowsTap: { !model.rowTouchMoved }),
            dispatch: model.dispatch)
        } else {
          DocumentStage(view: core.store.document, frame: frame, dispatch: model.dispatch)
        }
        if pull > 0 && !model.searching {
          HStack {
            Pixel("search")
            Text(Words.shell.searchTitle)
            Spacer()
          }
          .padding().background(Theme.panel).frame(height: pull, alignment: .bottom).clipped()
          .accessibilityHidden(true)
        }
      }
      .safeAreaInset(edge: .top, spacing: 0) {
        if size.isAccessibilitySize, core.store.document.path != nil || model.searching {
          documentTitle.fixedSize(horizontal: false, vertical: true)
            .multilineTextAlignment(.center).padding(.horizontal, 8)
            .frame(maxWidth: .infinity)
        }
      }
      .toolbarVisibility(size.isAccessibilitySize ? .hidden : .automatic, for: .navigationBar)
      .navigationDestination(for: SettingsPageId.self) { settingsScreen($0) }
      .themedBars()
      .opaqueBottomBarEdge()
      .navigationBarTitleDisplayMode(.inline)
      .contentBars(
        title: !size.isAccessibilitySize && (core.store.document.path != nil || model.searching)
          ? documentTitle : nil,
        bar: core.store.bars.visible && !model.searching && (wide || !model.drawer)
          ? contentBar(layout) : nil,
        dispatch: model.dispatch)
    }
    .disabled(model.loading)
    .accessibilityHidden(!wide && model.drawer && !model.settings)
    .contentAccessibilityActions(
      openSidebar: {
        if wide {
          if !model.docked, layout.hideable { model.dispatch(.command(id: .sidebarToggle)) }
        } else {
          settle { model.drawer = true }
        }
      },
      search: { settle { model.showSearch() } })
    .onChange(of: core.store.document, initial: true) { _, view in model.follow(view) }
  }
}

private struct SafariPage: UIViewControllerRepresentable {
  let url: URL
  func makeUIViewController(context: Context) -> SFSafariViewController {
    SFSafariViewController(url: url)
  }
  func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}

extension View {
  /// The content's end above the bottom bar fades into the theme's canvas. The system's scroll edge
  /// effect does not follow the theme: in light it painted a white band over the content's end, a
  /// stripe across the middle of a tabletop's upper half.
  @ViewBuilder func opaqueBottomBarEdge() -> some View {
    if #available(iOS 26, *) {
      scrollEdgeEffectHidden(true, for: .bottom)
        .overlay(alignment: .bottom) {
          LinearGradient(colors: [Theme.canvas.opacity(0), Theme.canvas], startPoint: .top,
                         endPoint: .bottom)
            .frame(height: 16).allowsHitTesting(false).accessibilityHidden(true)
        }
    } else {
      self
    }
  }

  /// The content's navigation bar: the title in its middle (`nil`: none), and the content bar
  /// (`bar`, the core's `BarsView.bar`; `nil`: hidden) in the system's bottom bar.
  func contentBars<Title: View>(title: Title?, bar: SurfaceView?, dispatch: @escaping (Action) -> Void)
    -> some View
  {
    toolbar {
      if let title {
        ToolbarItem(placement: .principal) { title }.withoutSystemBarMaterial()
      }
      if let bar {
        // The system's bottom bar, one bar button per item, a flexible space between groups.
        ToolbarItemGroup(placement: .bottomBar) {
          ForEach(Array(bar.items.enumerated()), id: \.element.key) { index, item in
            if index > 0, bar.items[index - 1].group != item.group { Spacer() }
            BarItem(item: item, dispatch: dispatch)
          }
        }.withoutSystemBarMaterial()
      }
    }
  }
}

/// No file open: the hint toward the sidebar, for the first launches.
struct EmptyContent: View {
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

extension UIScrollView {
  /// `View.opaqueBottomBarEdge` for the content's UIKit scroll views (the note's reader and
  /// editor), which SwiftUI's modifier does not reach.
  func hidesBottomBarEdge() {
    if #available(iOS 26, *) { bottomEdgeEffect.isHidden = true }
  }
}
