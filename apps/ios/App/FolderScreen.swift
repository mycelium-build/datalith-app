import SwiftUI

/// Picks a folder and lists its notes.
struct FolderScreen: View {
  private struct OpenFolder {
    let provider: FolderProvider
    let vault: MobileVault
    let children: [String: [Entry]]
    let files: [String: Entry]
  }

  private struct Loading {
    let id = UUID()
    let message: String
    let task: Task<OpenFolder, Error>
  }

  @State private var picking = false
  @State private var loading: Loading?
  @State private var folder: OpenFolder?
  @State private var failure: String?

  var body: some View {
    content
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .background(Colors.surface)
      .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
        Task { await open(result) }
      }
  }

  @ViewBuilder private var content: some View {
    if let loading {
      ProgressView(loading.message)
    } else if let folder {
      FolderContents(folder: folder) { picking = true }
    } else {
      ContentUnavailableView {
        Label {
          Text("No Folder Open").textStyle(.uiSection).foregroundStyle(Colors.text)
        } icon: {
          PixelIcon(.folder, size: Tokens.iconLg).foregroundStyle(Colors.textMuted)
        }
      } description: {
        if let failure {
          Text(failure).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
        }
      } actions: {
        Button("Open Folder") { picking = true }
      }
    }
  }

  /// Opening a folder gives up on the one still loading, so a slow folder never replaces a newer one.
  private func open(_ result: Result<URL, Error>) async {
    loading?.task.cancel()
    loading = nil
    do {
      let url = try result.get()
      let started = try load(url)
      loading = started
      let opened = await started.task.result
      guard loading?.id == started.id else { return }
      loading = nil
      folder = try opened.get()
    } catch {
      folder = nil
      failure = "This folder could not be opened."
    }
  }

  private func load(_ url: URL) throws -> Loading {
    let provider = try FolderProvider(root: url)
    let name = url.lastPathComponent
    let inICloud = provider.inICloud
    let task = Task.detached {
      let vault = MobileVault(provider: provider, readOnly: true)
      let entries = try vault.entries().filter { $0.folder || $0.readable || $0.icon == "image" }
      let children = Dictionary(grouping: entries, by: \.parent)
      let files = Dictionary(entries.filter { !$0.folder }.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
      return OpenFolder(provider: provider, vault: vault, children: children, files: files)
    }
    return Loading(
      message: inICloud ? "Loading “\(name)” from iCloud…" : "Loading “\(name)”…", task: task)
  }

  private struct FolderContents: View {
    let folder: OpenFolder
    let openFolder: () -> Void
    @State private var requested: NoteTabs.Action?
    @State private var tabs = NoteTabs()
    @State private var showingTabs = false
    @State private var failed = false
    @State private var expanded: Set<String> = []
    @State private var panel: Panel? = .files
    @State private var position = ScrollPosition(idType: Int.self)
    @State private var place = ReadingPlace.offset(0)

    private var document: OpenDocument? { tabs.current.document }

    var body: some View {
      let rows = FileTree.rows(in: folder.children, expanded: expanded)
      NavigationStack {
        GeometryReader { proxy in
          let layout = PanelLayout(insets: proxy.safeAreaInsets, size: proxy.size)
          SidePanels(layout: layout, panel: $panel, hasOutline: document?.headings != nil) {
            FileTree(
              rows: rows, expanded: $expanded, selected: document?.entry.path,
              pick: { navigate(.open($0), layout) },
              openInTab: { navigate(.newTab($0), layout) },
              openFolder: openFolder)
          } reader: {
            reader(layout)
          } outline: {
            if let headings = document?.headings {
              NoteOutline(headings: headings, position: $position) {
                if !layout.split { panel = nil }
              }
            }
          }
          .ignoresSafeArea(.container)
          .toolbar {
            NoteToolbar(layout: layout, panel: $panel, tabs: tabs, navigate: { navigate($0, layout) }) {
              showingTabs = true
            }
          }
          .sheet(isPresented: $showingTabs) {
            OpenNotes(tabs: tabs, select: { index in
              if index != tabs.selected {
                tabs.save(place)
                tabs.select(index)
                restore(layout)
              }
              showingTabs = false
            }, close: { index in
              let active = index == tabs.selected
              tabs.close(index)
              if active { restore(layout) }
            }, add: {
              tabs.save(place)
              tabs.add()
              restore(layout)
              showingTabs = false
            })
          }
          .task(id: requested) {
            if let requested { await load(requested, layout) }
          }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar, .bottomBar)
        .tint(Colors.text)
      }
      .alert("This File Could Not Be Opened", isPresented: $failed) {}
    }

    private func navigate(_ action: NoteTabs.Action, _ layout: PanelLayout) {
      requested = action
      if !layout.split { panel = nil }
    }

    private func load(_ action: NoteTabs.Action, _ layout: PanelLayout) async {
      guard let entry = tabs.current.destination(action) else {
        requested = nil
        return
      }
      do {
        let next = try await Task.detached { [folder] in
          try OpenDocument(entry: entry, vault: folder.vault, provider: folder.provider, files: folder.files.keys)
        }.value
        guard !Task.isCancelled else { return }
        tabs.save(place)
        tabs.open(next, for: action)
        restore(layout)
      } catch {
        guard !Task.isCancelled else { return }
        requested = nil
        failed = true
      }
    }

    private func restore(_ layout: PanelLayout) {
      requested = nil
      if !layout.split || (panel == .outline && document?.headings == nil) { panel = nil }
      place = tabs.current.place
      position = ScrollPosition(idType: Int.self)
    }

    @ViewBuilder private func reader(_ layout: PanelLayout) -> some View {
      if let document {
        NoteScreen(
          document: document, layout: layout, initial: tabs.current.place, position: position,
          onScroll: { position = $0 }, onPlace: { place = $0 })
          .environment(\.noteProvider, folder.provider)
          .environment(\.openURL, OpenURLAction { url in
            guard url.scheme == "datalith-reader" else { return .systemAction }
            let path = String(url.path(percentEncoded: false).dropFirst())
            guard let target = folder.files[path] else { return .discarded }
            navigate(.open(target), layout)
            return .handled
          })
          .id(document.entry.path)
          .id(tabs.current.id)
      } else if requested != nil {
        if folder.provider.inICloud { ProgressView("Loading from iCloud…") } else { ProgressView() }
      } else {
        EmptyTab()
      }
    }
  }
}
