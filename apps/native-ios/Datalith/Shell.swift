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
  @State private var editorControls = EditorControls()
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
          || model.todo.sheet != nil || model.base.hasSheet))
      .paneSheetHost(frame: layout.presentationPane)
      .background {
        ShellPan(
          blocked: model.settings || model.coreSheet || model.paneSharedFile != nil || model.picker || model.todo.sheet != nil
            || model.base.hasSheet,
          wide: wide, drawer: model.drawer,
          sidebarFrame: layout.sidebar, foldChanged: { fold = $0 },
          drawerWidth: width, editing: model.editing || model.todo.addFocused || model.base.cell != nil,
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
          if model.editing && model.focusEditorOnOpen { editorControls.editor?.becomeFirstResponder() }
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
    Text(model.searching ? "Search" : model.title)
      .themeFont(.headings, .headline, size: 20, family: !model.searching && model.documentKind == .image ? "Pixeloid Sans" : nil)
      .accessibilityAddTraits(.isHeader).accessibilityIdentifier("documentTitle")
  }

  private func content(wide: Bool) -> some View {
    NavigationStack {
      ZStack(alignment: .top) {
        Theme.canvas.ignoresSafeArea()
        if model.searching {
          SearchPanel(model: model)
        } else if model.documentKind == .image, let session = model.service, let path = model.path {
          ImageViewer(session: session, path: path).id(session.url.appendingPathComponent(path))
        } else if model.documentKind == .todo, model.hasText, model.path != nil {
          TodoListView(model: model, state: model.todo).id(model.path)
        } else if model.documentKind == .base, let path = model.path, !model.editing {
          BaseView(model: model, state: model.base, path: path).id(path)
        } else if (model.documentKind == .note || model.documentKind == .other), model.hasText, model.path != nil {
          NoteReader(model: model).id(model.path).frame(maxWidth: 700)
            .opacity(model.editing ? 0 : 1).allowsHitTesting(!model.editing)
            .accessibilityHidden(model.editing)
          if model.editing { NoteEditor(model: model, controls: editorControls).id(model.path) }
        } else if model.editing {
          NoteEditor(model: model, controls: editorControls).id(model.path)
        } else if model.hasText, model.path != nil {
          NoteReader(model: model).id(model.path).frame(maxWidth: 700)
        } else if model.path != nil {
          Text("Preview unavailable").foregroundStyle(Theme.muted)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
          Text("Choose a file in the sidebar").foregroundStyle(Theme.muted)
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
      .safeAreaInset(edge: .top, spacing: 0) {
        if size.isAccessibilitySize, model.path != nil || model.searching {
          documentTitle.fixedSize(horizontal: false, vertical: true)
            .multilineTextAlignment(.center).padding(.horizontal, model.searching ? 56 : 8)
            .frame(maxWidth: .infinity)
            .overlay(alignment: .trailing) {
              if model.searching {
                IconAction(icon: "close", label: "Cancel", id: "cancelSearch") {
                  model.searching = false
                }.padding(.trailing, 8)
              }
            }
        }
      }
      .toolbarVisibility(size.isAccessibilitySize ? .hidden : .automatic, for: .navigationBar)
      .navigationDestination(isPresented: settingsPresentation(onPad: false)) { SettingsView(vault: model.service?.url) }
      .themedBars()
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        if !size.isAccessibilitySize, model.path != nil || model.searching {
          ToolbarItem(placement: .principal) {
            documentTitle
          }.withoutSystemBarMaterial()
        }
        if (!model.editing || !editorControls.keyboardVisible) && !model.searching && (wide || !model.drawer) {
          ToolbarItemGroup(placement: .bottomBar) {
            if wide {
              IconAction(icon: "sidebar", label: "Toggle sidebar", id: "toggleSidebar") {
                settle { model.docked.toggle() }
              }
            }
            IconAction(icon: "arrow-left", label: "Back", id: "back") {
              if let file = model.back.last { Task { await model.navigate(file, via: .back, fromCore: false) } }
            }.disabled(model.back.isEmpty)
            IconAction(icon: "arrow-right", label: "Forward", id: "forward") {
              if let file = model.forward.last {
                Task { await model.navigate(file, via: .forward, fromCore: false) }
              }
            }.disabled(model.forward.isEmpty)
            Spacer()
            if model.hasText, model.writable, model.documentKind == .note || model.documentKind == .other || model.editing {
              IconAction(icon: model.editing ? "eye" : "pen", label: model.editing ? "Read" : "Edit", id: "document.toggleEdit") {
                if model.editing { editorControls.finish() } else { model.beginEditing(at: model.caret) }
              }.keyboardShortcut("e", modifiers: .command)
            }
            if let path = model.path, model.documentKind == .image || model.documentKind == .note || (model.documentKind == .other && model.hasText) {
              ShareFileAction(model: model, path: path)
            }
            if model.path != nil, model.documentKind == .todo {
              IconAction(icon: "funnel", label: "Filter & sort", id: "todoFilter") {
                model.todo.showFilters(search: false)
              }.overlay(alignment: .topTrailing) {
                if model.todo.active { Circle().fill(Theme.accent).frame(width: 7, height: 7).padding(5).allowsHitTesting(false) }
              }
            }
            if model.documentKind == .base, model.path != nil, !model.editing {
              if model.base.canCreateCard {
                IconAction(icon: "note-plus", label: "New card", id: "kanban.new") {
                  model.base.newCard = true
                }
              }
              HStack(spacing: 0) {
                if let graph = model.base.graph {
                  IconAction(icon: "maximize", label: "Fit", id: "graph.fit") { graph.fit() }
                  IconAction(icon: "search", label: "Find", id: "graph.find") {
                    model.base.findNode = true
                  }
                }
                if model.definitionWritable && !model.base.hasError {
                  IconAction(icon: "pen", label: "Edit definition", id: "editDefinition") {
                    model.beginEditing(at: 0)
                  }
                }
              }
            }
          }.withoutSystemBarMaterial()
        }
      }
    }
    .disabled(model.loading)
    .accessibilityHidden(!wide && model.drawer && !model.settings)
    .accessibilityAction(named: "Open sidebar") {
      if wide { model.docked = true } else { model.drawer = true }
    }
    .accessibilityAction(named: "Search vault") { model.showSearch() }
  }
}

private struct SafariPage: UIViewControllerRepresentable {
  let url: URL
  func makeUIViewController(context: Context) -> SFSafariViewController {
    SFSafariViewController(url: url)
  }
  func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}
