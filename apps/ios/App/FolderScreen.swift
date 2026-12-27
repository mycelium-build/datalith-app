import SwiftUI

/// Picks a folder and lists its notes.
struct FolderScreen: View {
  private struct OpenFolder {
    let provider: FolderProvider
    let vault: MobileVault
    let children: [String: [Entry]]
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
      return OpenFolder(provider: provider, vault: vault, children: children)
    }
    return Loading(
      message: inICloud ? "Loading “\(name)” from iCloud…" : "Loading “\(name)”…", task: task)
  }

  private struct FolderContents: View {
    let folder: OpenFolder
    let openFolder: () -> Void
    @State private var requested: Entry?
    @State private var document: OpenDocument?
    @State private var failed = false
    @State private var expanded: Set<String> = []
    @State private var panel: Panel? = .files
    @State private var position = ScrollPosition(idType: Int.self)

    var body: some View {
      let rows = FileTree.rows(in: folder.children, expanded: expanded)
      GeometryReader { proxy in
        let layout = PanelLayout(insets: proxy.safeAreaInsets, size: proxy.size)
        SidePanels(layout: layout, panel: $panel, hasOutline: document?.headings != nil) {
          FileTree(
            rows: rows, expanded: $expanded, selected: document?.entry.path,
            pick: { entry in
              requested = entry
              if !layout.split { panel = nil }
            }, openFolder: openFolder)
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
      }
      .task(id: requested) {
        guard let requested, requested != document?.entry else { return }
        do {
          let next = try await Task.detached { [folder] in
            try OpenDocument(entry: requested, vault: folder.vault, provider: folder.provider)
          }.value
          guard !Task.isCancelled else { return }
          position = ScrollPosition(idType: Int.self)
          document = next
          if panel == .outline && next.headings == nil { panel = nil }
        } catch {
          guard !Task.isCancelled else { return }
          self.requested = nil
          failed = true
        }
      }
      .alert("This File Could Not Be Opened", isPresented: $failed) {}
    }

    @ViewBuilder private func reader(_ layout: PanelLayout) -> some View {
      if let document {
        NoteScreen(document: document, layout: layout, position: position) { position = $0 }
          .id(document.entry.path)
      } else if requested != nil {
        if folder.provider.inICloud { ProgressView("Loading from iCloud…") } else { ProgressView() }
      } else {
        ContentUnavailableView("Select a Note", systemImage: "doc.text")
      }
    }
  }
}
