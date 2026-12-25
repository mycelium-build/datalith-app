import SwiftUI

/// Picks a folder and lists its notes.
struct FolderScreen: View {
  private struct OpenFolder {
    let name: String
    let inICloud: Bool
    let vault: MobileVault
    let notes: [Entry]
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
    NavigationStack {
      content
        .navigationTitle(folder?.name ?? "Datalith Duo")
        .toolbar {
          if folder != nil || loading != nil { Button("Open Folder") { picking = true } }
        }
    }
    .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
      Task { await open(result) }
    }
  }

  @ViewBuilder private var content: some View {
    if let loading {
      ProgressView(loading.message)
    } else if let folder {
      List(folder.notes, id: \.path) { note in
        NavigationLink(note.path) {
          NoteScreen(vault: folder.vault, path: note.path, title: note.title, inICloud: folder.inICloud)
        }
      }
    } else {
      ContentUnavailableView {
        Label("No Folder Open", systemImage: "folder")
      } description: {
        if let failure { Text(failure) }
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
      let notes = try vault.entries().filter { $0.icon == "note" }
      return OpenFolder(name: name, inICloud: inICloud, vault: vault, notes: notes)
    }
    return Loading(
      message: inICloud ? "Loading “\(name)” from iCloud…" : "Loading “\(name)”…", task: task)
  }
}
