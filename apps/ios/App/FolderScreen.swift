import SwiftUI

/// Picks a folder and lists its notes.
struct FolderScreen: View {
  let start: WindowNote?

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
      .task {
        guard let start, folder == nil else { return }
        var stale = false
        await open(Result {
          try URL(resolvingBookmarkData: start.folder, bookmarkDataIsStale: &stale)
        })
      }
      .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
        Task { await open(result) }
      }
  }

  @ViewBuilder private var content: some View {
    if let loading {
      ProgressView(loading.message)
    } else if let folder {
      FolderContents(folder: folder, initialFile: start?.path) { picking = true }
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
      try OpenFolder(root: url, provider: provider)
    }
    return Loading(
      message: inICloud ? "Loading “\(name)” from iCloud…" : "Loading “\(name)”…", task: task)
  }
}
