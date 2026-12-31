import SwiftUI

struct FolderContents: View {
  @State private var panelMotion = PanelMotion()
  @State private var directory: FolderIndex
  @Environment(\.colorScheme) private var appearance
  @Environment(\.scenePhase) private var phase
  private var folder: OpenFolder { directory.current }
  private var blocksRefresh: Bool { fileBusy || cell != nil || resolvingVersion }
  let initialFile: String?
  @Environment(\.openWindow) private var openWindow
  let incoming: NoteLink?
  let reading: (String?) -> Void
  let internalLink: (URL) -> Void
  let follow: (NoteLink) -> Void
  let openFolder: () -> Void
  @State private var preview: ImagePreview?
  @State private var closingImage = false
  @State private var imageSizes = ImageSizes()
  @State private var settings = false
  @Namespace private var tabZoom
  @Environment(\.accessibilityReduceMotion) private var reduced
  @State private var tabOrigin: CGRect?
  @State private var taskFilters = TaskFilters()
  @State private var composingTask = false
  @State private var searching = false
  @State private var lastQuery = ""
  @State private var links = NoteLinks()
  @State private var draft: NoteDraft?
  @State private var editRequest: Task<Void, Never>?
  @State private var fileBusy = false
  @State private var resolvingVersion = false
  @State private var cell: BaseCellEdit?
  @State private var reveal: String?
  @State private var expanded: Set<String> = []
  let navigation: ReaderNavigation

  init(folder: OpenFolder, navigation: ReaderNavigation, initialFile: String?, incoming: NoteLink?, reading: @escaping (String?) -> Void,
    internalLink: @escaping (URL) -> Void, follow: @escaping (NoteLink) -> Void, openFolder: @escaping () -> Void) {
    _directory = State(initialValue: FolderIndex(folder))
    self.navigation = navigation
    self.initialFile = initialFile
    self.incoming = incoming
    self.follow = follow
    self.reading = reading
    self.internalLink = internalLink
    self.openFolder = openFolder
  }

  var body: some View {
    GeometryReader { proxy in
      let layout = PanelLayout(proxy: proxy)
      Group {
        if layout.phone {
          workspace(layout, windowInsets: layout.insets)
        } else {
          NavigationStack {
            GeometryReader { inner in workspace(PanelLayout(proxy: inner), windowInsets: layout.insets) }
              .navigationBarTitleDisplayMode(.inline)
              .toolbarBackground(.hidden, for: .navigationBar, .bottomBar)
          }
          .overlay(alignment: .topLeading) {
            if layout.tablet, preview != nil {
              panelMotion.tabletBar(layout, navigation.panel(layout)) { left, _ in
                closeImage.offset(x: max(left, layout.windowButtons))
              }
            }
          }
          .overlay {
            if layout.titlesAboveBar {
              PanelTitles(layout: layout, open: OpenPanel(navigation: navigation, layout: layout), motion: panelMotion)
              if preview == nil { MovingTabs(toolbar: toolbar(layout)) }
            }
          }
        }
      }
      .onChange(of: navigation.document?.entry.path, initial: true) { _, path in reading(path) }
      .onChange(of: incoming, initial: true) { _, destination in
        guard let destination else { return }
        afterEditing(layout) {
          follow(destination)
          if destination.targets(folder) {
            directory.follow(destination.path, navigation: navigation, newTab: navigation.document != nil)
          }
        }
      }
      .disabled(resolvingVersion)
      .backgroundPreferenceValue(FileEditorBusy.self) { busy in cloudVersions(layout, busy: busy) }
      .modifier(fileOperations(layout))
    }
    .tint(Colors.text)
    .onChange(of: navigation.document?.entry.path) {
      taskFilters = TaskFilters()
    }
    .onPreferenceChange(FileEditorBusy.self) { fileBusy = $0 }
    .onAppear { folder.downloads?.start() }
    .onDisappear {
      editRequest?.cancel()
      folder.downloads?.cancel()
    }
    .onChange(of: folder.downloads?.running) { _, running in
      if running == false { directory.refresh(navigation, excluding: draft, watching: true) }
    }
    .task(id: phase) {
      if phase == .active {
        await directory.observe(navigation, busy: { blocksRefresh }) { draft }
      }
    }
    .onChange(of: phase) { _, value in
      if value == .active && cell == nil { directory.refresh(navigation, excluding: draft) }
      if value == .inactive { finishCell {} }
    }
    .alert("Couldn’t Open File", isPresented: navigation.errorAlert) {}
  }

  @ViewBuilder private func cloudVersions(_ layout: PanelLayout, busy: Bool) -> some View {
    if folder.provider.inICloud, !folder.readOnly, let entry = navigation.document?.entry, entry.readable, navigation.document?.downloading == false {
      CloudVersions(folder: folder, entry: entry, navigation: navigation, draft: $draft,
        saving: $resolvingVersion, composingTask: composingTask,
        available: !busy && !settings && !searching && !navigation.showingTabs && cell == nil && preview == nil) { replaced in
        guard navigation.document?.entry.path == entry.path else { return }
        if replaced, let draft {
          draft.useOtherVersion { path in
            Task { await finishEditing(draft, path: path, layout: layout) }
          }
        } else {
          directory.refresh(navigation, excluding: draft)
        }
      }
      .id(entry.path)
      .id(navigation.tabs.current.id)
    }
  }

  private func fileOperations(_ layout: PanelLayout) -> FileOperations {
    FileOperations(folder: folder, layout: layout, navigation: navigation,
      editing: draft != nil, inDrawer: !layout.split && navigation.panel(layout) == .files,
      afterEditing: { afterEditing(layout, failed: $0, then: $1) },
      shared: { directory.refresh(navigation, excluding: draft) },
      newTab: { navigate(.newTab($0), layout) },
      complete: { changed($0, layout, restoring: $1) })
  }

  private var displayedTabs: NoteTabs {
    folder.downloads == nil ? navigation.tabs : navigation.tabs.showingDownload(navigation.requested)
  }

  private func workspace(_ layout: PanelLayout, windowInsets: EdgeInsets) -> some View {
    let rows = FileTree.rows(in: folder.children, expanded: expanded)
    let actions = actions(layout)
    return SidePanels(layout: layout, windowInsets: windowInsets, open: OpenPanel(navigation: navigation, layout: layout),
      hasOutline: navigation.document?.headings != nil, column: readsInColumn, motion: panelMotion) {
      FileTree(
        rows: rows, downloads: folder.downloads, bottomInset: layout.split ? windowInsets.bottom : layout.insets.bottom,
        expanded: $expanded, reveal: reveal, selected: displayedTabs.current.document?.entry.path,
        pick: { navigate(.open($0), layout) },
        folderName: folder.root.lastPathComponent, openFolder: { afterEditing(layout, then: openFolder) },
        settings: { afterEditing(layout) { settings = true } })
    } reader: { layout in
      if layout.phone {
        NavigationStack {
          page(layout)
            .background(Colors.surface)
            .ignoresSafeArea(.container)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.hidden, for: .navigationBar, .bottomBar)
        }
      } else {
        page(layout)
      }
    } outline: {
      if let draft, navigation.panel(layout)?.shows(.outline) == true {
        DraftOutline(draft: draft, catalog: folder.catalog) {
          if !layout.split { navigation.closeDrawer() }
        }
      } else if let document = navigation.document, let headings = document.headings {
        ReaderOutline(title: document.entry.title, headings: headings, navigation: navigation) {
          preview = nil
          if !layout.split { navigation.closeDrawer() }
        }
      }
    }
    .ignoresSafeArea(.container)
    .onChange(of: navigation.document?.entry.path) { preview = nil }
    .onChange(of: navigation.requested) { preview = nil }
    .onChange(of: layout.split) { _, _ in navigation.closeDrawer() }
    .sheet(isPresented: $settings) {
      // A presented sheet can retain its previous override when the window returns to System.
      SettingsView().preferredColorScheme(appearance)
    }
    .sheet(isPresented: layout.titlesAboveBar ? .constant(false) : $searching) { searchView(layout) }
    .sheet(isPresented: navigation.tabSheet, onDismiss: {
      withAnimation(Feedback.shift) { tabOrigin = nil }
    }) {
      OpenNotes(tabs: displayedTabs, layout: layout, select: { index, rect in
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
          if !reduced && draft == nil { tabOrigin = rect }
          actions.select(index)
        }
      }, close: actions.close, add: actions.add)
      .navigationTransition(.zoom(sourceID: "tabs", in: tabZoom))
    }
    .onAppear {
      if let initialFile, let file = folder.files[initialFile], navigation.document == nil {
        navigate(.open(file), layout)
      }
    }
    .task(id: navigation.requested) { await loadRequested(layout) }
  }

  private var readsInColumn: Bool {
    guard let document = navigation.document else { return false }
    return document.headings != nil || document.entry.icon == "todo"
  }

  private var closeImage: some View {
    Button { closingImage = true } label: { PixelIcon(.close) }
      .buttonStyle(RoundControl(.floating))
      .accessibilityLabel("Close")
      .padding(.leading, Tokens.marginIos)
      .padding(.top, Tokens.fib8)
  }

  private func page(_ layout: PanelLayout) -> some View {
    let actions = actions(layout)
    return reader(layout)
      .visualEffect { [tabOrigin] view, proxy in
        let frame = proxy.frame(in: .global)
        let origin = tabOrigin ?? frame
        return view.scaleEffect(x: origin.width / max(frame.width, 1), y: origin.height / max(frame.height, 1))
          .offset(x: origin.midX - frame.midX, y: origin.midY - frame.midY)
      }
      .environment(\.imagePreview, $preview)
      .overlay(alignment: .bottom) { PageNotice().padding(.bottom, layout.reading.insets.bottom) }
      .accessibilityHidden(preview != nil)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .overlay(alignment: .top) {
        if let preview {
          ImageViewport(preview: preview, closing: closingImage) { self.preview = nil }
            .onDisappear { closingImage = false }
            .overlay(alignment: .topLeading) {
              if !layout.tablet { closeImage.padding(.top, layout.insets.top) }
            }
            .accessibilityAction(.escape) { closingImage = true }
        } else if layout.tablet && !layout.split {
          TabletTabs(tabs: displayedTabs, actions: actions)
            .padding(.horizontal, Tokens.fib13)
            .padding(.top, layout.insets.top)
        }
      }
    .onPreferenceChange(TaskComposerPresented.self) { composingTask = $0 }
    .safeAreaBar(edge: .bottom, spacing: 0) {
      if layout.duoBar && preview == nil && draft == nil && cell == nil && !composingTask {
        DuoBar(toolbar: toolbar(layout))
      }
    }
    .toolbar {
      if !hasViewTools(layout) { toolbar(layout) }
    }
    .toolbarVisibility(barVisibility(layout), for: .navigationBar)
    .toolbarVisibility(barVisibility(layout, bottom: true), for: .bottomBar)
  }

  private func loadRequested(_ layout: PanelLayout) async {
    guard let requested = navigation.requested else { return }
    await navigation.load(requested, layout, folder: folder)
    guard !Task.isCancelled, let document = navigation.document else { return }
    switch requested {
    case .open(let entry), .newTab(let entry):
      let mode = documentMode(preference: Preferences.shared.opening.mode, path: entry.path,
        readOnly: folder.readOnly, created: false)
      if entry.path == document.entry.path && mode == .editing { beginEditing(navigation.cursor) }
    default: break
    }
  }

  private func hasViewTools(_ layout: PanelLayout) -> Bool {
    guard layout.tablet || layout.column else { return false }
    if case .text = displayedTabs.current.document?.content { return true }
    return false
  }

  private func searchView(_ layout: PanelLayout) -> VaultSearch {
    VaultSearch(folder: folder, query: $lastQuery, recents: navigation.recent.compactMap { folder.files[$0] },
      popover: layout.titlesAboveBar, retry: { directory.refresh(navigation, excluding: draft, retryDownloads: true) }) {
      navigate($0, layout)
    }
  }

  private func toolbar(_ layout: PanelLayout) -> NoteToolbar {
    NoteToolbar(layout: layout, motion: panelMotion, open: OpenPanel(navigation: navigation, layout: layout), tabs: displayedTabs, actions: actions(layout),
        navigate: { navigate($0, layout) }, tabZoom: tabZoom, showTabs: { finishCell(navigation.showTabs) },
        search: { finishCell { searching = true } }, searching: $searching, searchView: { searchView(layout) },
        edit: { beginEditing(navigation.cursor) }, editing: draft != nil)
  }

  private func navigate(_ action: NoteTabs.Action, _ layout: PanelLayout) {
    afterEditing(layout) { navigation.navigate(action) }
  }

  private func actions(_ layout: PanelLayout) -> TabActions {
    let actions = navigation.tabActions(layout, folder: folder, openWindow: openWindow)
    guard draft != nil || cell != nil else { return actions }
    return TabActions(select: { index in
      if index == navigation.tabs.selected { actions.select(index) }
      else { afterEditing(layout) { actions.select(index) } }
    }, close: { index in
      afterEditing(layout) { actions.close(index) }
    }, add: {
      afterEditing(layout, then: actions.add)
    }, newWindow: { path in
      afterEditing(layout) { actions.newWindow(path) }
    })
  }

  private func editor(_ draft: NoteDraft, _ layout: PanelLayout) -> some View {
    NoteEditor(draft: draft, catalog: folder.catalog) { path in
      Task { await finishEditing(draft, path: path, layout: layout) }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  private func barVisibility(_ layout: PanelLayout, bottom: Bool = false) -> Visibility {
    if bottom && !layout.column && (draft != nil || cell != nil || composingTask) { return .hidden }
    if preview != nil { return .hidden }
    if draft != nil && layout.phone { return .hidden }
    if composingTask && layout.phone && layout.fullWidth > layout.fullHeight { return .hidden }
    return layout.phone && navigation.barsHidden ? .hidden : .automatic
  }

  private func changed(_ result: FileChange.Result, _ layout: PanelLayout, restoring closed: [NoteTabs.Closed] = []) {
    directory.replace(result.folder)
    navigation.apply(result, layout, restoring: closed)
    expanded = Set(expanded.compactMap(result.destination))
    if let target = result.expand {
      var parent = target
      while !parent.isEmpty {
        expanded.insert(parent)
        parent = (parent as NSString).deletingLastPathComponent
      }
    }
    reveal = result.moved?.new ?? result.reveal
    if result.edit && result.open == navigation.document?.entry.path { beginEditing(0) }
  }

  private func afterEditing(_ layout: PanelLayout, failed: @escaping () -> Void = {}, then action: @escaping () -> Void) {
    guard let draft else { finishCell(failed: failed, action); return }
    draft.finish(copy: false, failed: failed) { path in
      Task {
        if await finishEditing(draft, path: path, layout: layout) { action() } else { failed() }
      }
    }
  }

  private func finishCell(failed: @escaping () -> Void = {}, _ action: @escaping () -> Void) {
    guard let cell else { action(); return }
    cell.finish(in: folder, opened: navigation.tabs.opened, failed: failed) { result in
      if let result {
        directory.replace(result.folder)
        for document in result.documents.values { navigation.update(document) }
      }
      self.cell = nil
      action()
    }
  }

  private func beginEditing(_ cursor: Int) {
    guard let document = navigation.document, document.source != nil, draft == nil else { return }
    let tab = navigation.tabs.current.id
    editRequest?.cancel()
    editRequest = Task {
      @MainActor func current() -> Bool {
        !Task.isCancelled && navigation.tabs.current.id == tab && navigation.document?.entry == document.entry
          && navigation.requested == nil && draft == nil
      }
      let next = await document.beginEditing(in: folder, cursor: cursor, canStart: current)
      guard current() else { return }
      guard let next else { navigation.fileMissing(); return }
      navigation.beforeEditing()
      draft = next
    }
  }

  @discardableResult private func finishEditing(_ draft: NoteDraft, path: String, layout: PanelLayout) async -> Bool {
    do {
      let (updated, documents) = try await Task.detached { [folder, original = draft.entry.path] in
        var updated = folder
        try updated.refresh()
        let documents = try Set([original, path]).compactMap { key in
          try updated.files[key].map { try OpenDocument(entry: $0, folder: updated) }
        }
        return (updated, documents)
      }.value
      guard documents.contains(where: { $0.entry.path == path }) else { throw VaultError.Unavailable }
      directory.replace(updated)
      navigation.reloaded(documents, select: path, cursor: draft.cursor, layout: layout)
      self.draft = nil
      return true
    } catch {
      draft.reloadFailed()
      return false
    }
  }

  @ViewBuilder private var loadingDocument: some View {
    VStack(spacing: Tokens.fib8) {
      ProgressView()
      if folder.provider.inICloud { Text("Loading from iCloud…").textStyle(.uiSecondary) }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  @ViewBuilder private func reader(_ layout: PanelLayout) -> some View {
    if let draft {
      editor(draft, layout)
        .padding(.top, layout.insets.top + layout.tabRowHeight)
        .padding(.bottom, layout.inputBottom)
    } else if navigation.requested != nil && folder.downloads != nil {
      loadingDocument
    } else if let document = navigation.document {
      content(document, layout.reading)
        .environment(\.passage, navigation.passage)
        .id(document.entry.path)
        .id(navigation.tabs.current.id)
    } else if navigation.requested != nil {
      loadingDocument
    } else {
      EmptyTab()
    }
  }

  @ViewBuilder private func content(_ document: OpenDocument, _ layout: PanelLayout) -> some View {
    if document.downloading {
      if let downloads = folder.downloads, downloads.paused || downloads.failed.contains(document.entry.path) {
        DownloadProgress(downloads: downloads)
      } else {
        EmptyTab().task(id: folder.listingFinished) {
          await directory.restore(document.entry, navigation: navigation, missing: { actions(layout).close(navigation.tabs.selected) })
        }
      }
    } else if case .text(let source) = document.content {
      let top = layout.insets.top + (layout.phone ? 0 : Tokens.fib13) + layout.tabRowHeight
      let shared = layout.tablet || layout.column ? toolbar(layout) : nil
      if document.entry.icon == "base", let downloads = folder.downloads, downloads.incomplete {
        DownloadProgress(downloads: downloads)
          .documentTools(layout, shared, count: 0) { EmptyView() }
      } else if document.entry.icon == "todo" {
        TaskScreen(entry: document.entry, source: source, folder: folder, layout: layout, toolbar: shared,
          top: top, hideBars: navigation.hideBars, updated: navigation.update,
          filters: taskFilters, setFilters: { taskFilters = $0 })
      } else {
        BaseScreen(entry: document.entry, source: source, folder: folder, layout: layout, toolbar: shared,
          top: top, opened: navigation.tabs.opened, place: navigation.tabs.current.base, hideBars: navigation.hideBars,
          cell: cell, setCell: { cell = $0 }, finishCell: { finishCell($0) },
          open: { path in
            if let entry = folder.files[path] { navigate(.open(entry), layout) }
          }, changed: { changed($0, layout) })
          .environment(\.noteProvider, folder.provider)
      }
    } else {
      note(document, layout)
    }
  }

  private func note(_ document: OpenDocument, _ layout: PanelLayout) -> some View {
    NoteScreen(
      document: document, layout: layout, initial: navigation.place, navigation: navigation,
      edit: beginEditing, hideBars: { hidden in
        if layout.phone { navigation.hideBars(hidden) }
      })
      .equatable()
      .environment(\.noteProvider, folder.provider)
      .environment(\.imageSizes, imageSizes)
      .task(id: document.pendingText) { await navigation.resolveLinks(in: folder) }
      .environment(\.openURL, links.update { follow($0, from: document, layout) })
  }

  private func follow(_ url: URL, from document: OpenDocument, _ layout: PanelLayout) -> OpenURLAction.Result {
    if url.scheme == "datalith" { internalLink(url); return .handled }
    let path = String(url.path(percentEncoded: false).dropFirst())
    if url.scheme == "datalith-waiting" {
      directory.follow(path, navigation: navigation, newTab: false, relativeTo: document.entry.path)
      return .handled
    }
    guard url.scheme == "datalith-reader" else { return .systemAction }
    guard let target = folder.files[path.isEmpty ? document.entry.path : path] else {
      guard !folder.listingFinished else { return .discarded }
      directory.follow(path, navigation: navigation, newTab: false, heading: url.fragment(percentEncoded: false))
      return .handled
    }
    if let heading = url.fragment(percentEncoded: false) {
      navigate(.heading(target, heading), layout)
    } else {
      navigate(.open(target), layout)
    }
    return .handled
  }
}
