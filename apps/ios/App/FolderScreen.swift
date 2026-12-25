import SwiftUI

/// Picks a folder and lists its notes.
struct FolderScreen: View {
  private struct OpenFolder {
    let name: String
    let vault: MobileVault
    let notes: [Entry]
  }

  @State private var picking = false
  @State private var loading = false
  @State private var folder: OpenFolder?
  @State private var failure: String?

  var body: some View {
    NavigationStack {
      content
        .navigationTitle(folder?.name ?? "Datalith Duo")
        .toolbar {
          if folder != nil { Button("Open Folder") { picking = true } }
        }
    }
    .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
      Task { await open(result) }
    }
  }

  @ViewBuilder private var content: some View {
    if loading {
      ProgressView()
    } else if let folder {
      List(folder.notes, id: \.path) { note in
        NavigationLink(note.path) {
          NoteScreen(vault: folder.vault, path: note.path, title: note.title)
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

  private func open(_ result: Result<URL, Error>) async {
    loading = true
    defer { loading = false }
    do {
      let url = try result.get()
      folder = try await Task.detached {
        let vault = MobileVault(provider: try FolderProvider(root: url), readOnly: true)
        let notes = try vault.entries().filter { $0.icon == "note" }
        return OpenFolder(name: url.lastPathComponent, vault: vault, notes: notes)
      }.value
    } catch {
      folder = nil
      failure = "This folder could not be opened."
    }
  }
}
