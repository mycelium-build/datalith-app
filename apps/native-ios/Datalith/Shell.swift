import SafariServices
import SwiftUI

struct Shell: View {
  @Bindable var model: AppModel
  @Environment(\.horizontalSizeClass) private var horizontalSize
  @Environment(\.displayScale) private var displayScale
  @State private var translation: CGFloat = 0
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var fold: FoldState = .unavailable
  @State private var pull: CGFloat = 0
  @Environment(\.colorScheme) private var scheme
  private let core = Core.shared

  var body: some View {
    GeometryReader { geo in
      let layout = PaneLayout(size: geo.size, regular: horizontalSize == .regular,
                              accessible: size.isAccessibilitySize, docked: model.docked,
                              editing: model.editing, fold: fold, division: division(in: geo),
                              // The parity walk sets the layout class, whatever the window.
                              columns: AppModel.walking && core.store.shell.layout == .wide)
      let wide = layout.wide
      let width = layout.sidebar.width
      let reveal = model.settings ? 0 : min(width, max(0, (model.drawer ? width : 0) + translation))
      ZStack(alignment: .topLeading) {
        contentPane(wide: wide)
          .environment(\.presentsInPane, layout.presentationPane != nil)
          .frame(width: layout.content.width, height: layout.content.height)
          .offset(x: layout.content.minX, y: layout.content.minY)
        if wide, !layout.sidebar.isEmpty {
          sidebar(docked: true, viewportWidth: geo.size.width)
            .overlay(alignment: .trailing) {
              if layout.posture == .columns { Theme.border.frame(width: 1 / displayScale) }
            }
            .frame(width: width, height: layout.sidebar.height)
            .offset(x: layout.sidebar.minX, y: layout.sidebar.minY)
        }
        if !wide {
          if reveal > 0 {
            Color(uiColor: Theme.ui("overlay", fallback: .black))
              .opacity(reveal / width)
              .ignoresSafeArea(.container)
              .allowsHitTesting(false)
            Button {
              settle { model.drawer = false }
            } label: {
              Color.clear.contentShape(Rectangle())
            }
            .frame(width: geo.size.width - reveal)
            .ignoresSafeArea(.container, edges: .vertical)
            .offset(x: reveal)
            .buttonStyle(.plain)
            .accessibilityLabel("Close sidebar").accessibilityIdentifier("closeSidebar")
            .accessibilityAction(.escape) { settle { model.drawer = false } }
            sidebar(docked: false, viewportWidth: geo.size.width).frame(width: width)
              .offset(x: reveal - width)
              .transition(.move(edge: .leading))
              .accessibilityAction(.escape) { settle { model.drawer = false } }
          }
        }
      }
      .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
      .disabled(layout.presentationPane != nil && (
        model.coreSheet || model.paneSharedFile != nil || model.safariURL != nil
          || model.graph.findNode))
      .paneSheetHost(frame: layout.presentationPane)
      .background {
        ShellPan(
          blocked: model.settings || model.coreSheet || model.paneSharedFile != nil || model.picker
            || model.graph.findNode,
          wide: wide, drawer: model.drawer,
          sidebarFrame: layout.sidebar, foldChanged: { fold = $0 },
          drawerWidth: width, editing: model.editing || model.todoFocus.typing || cellOpen,
          searching: model.searching,
          rowTouchMoved: { model.rowTouchMoved = $0 },
          moved: { axis, delta in
            switch axis {
            case .drawer:
              translation = delta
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
      .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: layout.posture)
      .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: model.drawer)
      .onChange(of: wide, initial: true) { _, wide in
        translation = 0
        pull = 0
        // Wide layouts dock the sidebar; the core closes the drawer.
        if !AppModel.walking { core.dispatch(.layoutChanged(class: wide ? .wide : .compact)) }
      }
      .onChange(of: scheme, initial: true) { _, scheme in
        core.dispatch(.systemAppearanceChanged(dark: scheme == .dark))
      }
    }.appAppearance().environment(model)
  }

  private func division(in geometry: GeometryProxy) -> CGRect? {
    guard #available(iOS 27.1, *), fold != .closed else { return nil }
    // A flat hinge may be classified as an inactive division. It still
    // separates our panes. On single-display devices there is no such region.
    return geometry.reservedRegions(kind: .division, options: [.includeInactive],
                                    layoutDirectionBehavior: .fixed).first?.frame
  }

  private func contentPane(wide: Bool) -> some View {
    content(wide: wide)
      .paneSheet(item: $model.paneSharedFile) { file in
        ActivitySheet(file: file) { model.paneSharedFile = nil }
      }
      .paneSheet(isPresented: settingsPresentation(onPad: true)) {
        NavigationStack {
          SettingsView(vault: model.service?.url).toolbar {
            ToolbarItem(placement: .confirmationAction) {
              Button("Done") { model.settings = false }
            }.withoutSystemBarMaterial()
          }
        }.appAppearance().presentationSizing(.form)
      }
      .paneSheet(
        isPresented: Binding(
          get: { core.store.shell.sheet != nil },
          set: { if !$0, core.store.shell.sheet != nil { core.dispatch(.sheetDismissed) } }),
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
        if let sheet = core.store.shell.sheet {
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

  private func settingsPresentation(onPad: Bool) -> Binding<Bool> {
    Binding(get: { (UIDevice.current.userInterfaceIdiom == .pad) == onPad && model.settings },
            set: { if (UIDevice.current.userInterfaceIdiom == .pad) == onPad { model.settings = $0 } })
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
    Text(model.searching ? "Search" : core.store.document.title)
      .themeFont(.headings, .headline, size: 20, family: !model.searching && model.documentKind == .image ? "Pixeloid Sans" : nil)
      .accessibilityAddTraits(.isHeader).accessibilityIdentifier("documentTitle")
  }

  /// What the core's content screens borrow from these screens until their slices.
  private var frame: DocumentFrame {
    let model = model
    let visit = core.store.document.visit
    return DocumentFrame(
      loadImage: { file in
        guard let service = model.service else { return nil }
        return await service.picture(file)
      },
      position: { model.position(of: $0) },
      report: { model.report($0, $1) },
      anchor: { model.editorAnchorY = $0 },
      anchorY: model.editorAnchorY,
      todoFocus: model.todoFocus,
      touchMoved: { model.rowTouchMoved },
      cover: { file in
        guard let service = model.service else { return nil }
        return await service.cover(file)
      },
      graph: { name in
        AnyView(Group {
          if model.visit == visit, let path = model.path {
            ZStack {
              Color.clear
              if let scene = model.graph.graph {
                BaseGraphView(model: model, state: model.graph, scene: scene)
              }
            }
            .task(id: name) {
              if let service = model.service { await model.graph.load(service, path: path, view: name) }
            }
          }
        })
      },
      image: {
        AnyView(Group {
          if model.visit == visit, let session = model.service, let path = model.path {
            ImageViewer(session: session, path: path).id(session.url.appendingPathComponent(path))
          }
        })
      })
  }

  /// A cell of the Base shown is being edited.
  private var cellOpen: Bool {
    if case .base(let base) = core.store.document.body { return base.cell != nil }
    return false
  }

  /// The graph's Fit and Find, the old graph screen's (until S7), after the content bar.
  private var graphTools: AnyView? {
    guard !model.searching, let graph = model.graph.graph,
      case .base(let base) = core.store.document.body, base.body == .graph
    else { return nil }
    return AnyView(HStack(spacing: 0) {
      IconAction(icon: "maximize", label: "Fit", id: "graph.fit") { graph.fit() }
      IconAction(icon: "search", label: "Find", id: "graph.find") {
        model.graph.findNode = true
      }
    })
  }

  private func content(wide: Bool) -> some View {
    NavigationStack {
      ZStack(alignment: .top) {
        Theme.canvas.ignoresSafeArea()
        if model.searching {
          ScreenHost(
            screen: .search, content: .search(core.store.search, allowsTap: { !model.rowTouchMoved }),
            dispatch: model.dispatch)
        } else {
          DocumentHost(view: core.store.document, frame: frame, dispatch: model.dispatch)
            .id(core.store.document.visit)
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
      .safeAreaInset(edge: .top, spacing: 0) {
        if size.isAccessibilitySize, core.store.document.path != nil || model.searching {
          documentTitle.fixedSize(horizontal: false, vertical: true)
            .multilineTextAlignment(.center).padding(.horizontal, 8)
            .frame(maxWidth: .infinity)
        }
      }
      .toolbarVisibility(size.isAccessibilitySize ? .hidden : .automatic, for: .navigationBar)
      .navigationDestination(isPresented: settingsPresentation(onPad: false)) { SettingsView(vault: model.service?.url) }
      .themedBars()
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        if !size.isAccessibilitySize, core.store.document.path != nil || model.searching {
          ToolbarItem(placement: .principal) {
            documentTitle
          }.withoutSystemBarMaterial()
        }
        if core.store.bars.visible, !model.searching, wide || !model.drawer {
          ToolbarItem(placement: .bottomBar) {
            HStack(spacing: 0) {
              SurfaceHost(surface: core.store.bars.bar, dispatch: model.dispatch)
              // Beside the content bar, never inside it: the graph's own tools until S7.
              if let graphTools { graphTools }
            }
          }.withoutSystemBarMaterial()
        }
      }
    }
    .disabled(model.loading)
    .accessibilityHidden(!wide && model.drawer && !model.settings)
    .accessibilityAction(named: "Open sidebar") {
      if wide {
        if !model.docked { model.dispatch(.command(id: .sidebarToggle)) }
      } else {
        model.drawer = true
      }
    }
    .accessibilityAction(named: "Search vault") { model.showSearch() }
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
