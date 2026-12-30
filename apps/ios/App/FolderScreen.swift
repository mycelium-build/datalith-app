import SwiftUI

struct NoteLink: Equatable {
  let vault: String
  let path: String

  func targets(_ folder: OpenFolder) -> Bool {
    vault == (folder.readOnly ? "Documentation" : folder.root.lastPathComponent)
  }
}

struct FolderScreen: View {
  let start: WindowNote?
  @Environment(\.scenePhase) private var phase
  @State private var navigation = ReaderNavigation()
  @State private var resume: NoteTabs.Session?
  private var sessionKey: String { "reading." + (start?.id.uuidString ?? "main") }
  @State private var recent = SavedFolder.recent
  @State private var picking = false
  @State private var switching = false
  @State private var choice: VaultChoice?
  @State private var loading: Task<Void, Never>?
  @State private var folder: OpenFolder?
  @State private var first: String?
  @State private var lost: SavedFolder?
  @State private var removed: String?
  @State private var failure: String?
  @State private var link: NoteLink?
  @State private var pending: NoteLink?
  @State private var currentFile: String?

  var body: some View {
    content
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .background(Colors.surface)
      .task { openWindowNote() }
      .onChange(of: phase) { _, value in
        if value != .active { saveSession(forLaunch: true) }
      }
      .onOpenURL { receive($0, external: true) }
      .alert("Open “\(pending?.path ?? "")”?", isPresented: Binding(
        get: { pending != nil }, set: { if !$0 { pending = nil } }
      ), presenting: pending) { destination in
        Button("Cancel", role: .cancel) {}
        Button("Open") { accept(destination) }
      } message: { destination in
        Text("A link from another app points to this file in “\(destination.vault)”.")
      }
      .sheet(isPresented: $switching, onDismiss: takeChoice) {
        VaultHome(recent: recent, current: folder?.root.standardizedFileURL.path, pick: { value in
          choice = value
          switching = false
        }, forget: forget, notice: feedback)
      }
      .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
        guard case .success(let url) = result else { return }
        if SavedFolder.isTrashed(url) { failure = SavedFolder.restoreMessage }
        else { open(url, replacing: lost) }
      }
      .overlay(alignment: .bottom) {
        if !switching && (folder != nil || lost != nil) { feedback?.padding(.bottom, Tokens.fib13) }
      }
  }

  private var feedback: FileMessage? {
    if let failure {
      FileMessage(message: failure, dismiss: { self.failure = nil }, error: true)
    } else if removed != nil {
      FileMessage(message: "Removed from Recents. No files were deleted.", dismiss: { self.removed = nil })
    } else { nil }
  }

  @ViewBuilder private var content: some View {
    if let lost {
      missing(lost)
    } else if let folder {
      FolderContents(folder: folder, navigation: navigation, initialFile: first, incoming: link,
        reading: { path in
          currentFile = path
          if let path { folder.catalog.prioritize(path: path) }
        }, internalLink: { receive($0, external: false) }, follow: follow,
        openFolder: {
          recent = SavedFolder.recent
          switching = true
        })
      .environment(\.indexingCatalog, folder.catalog)
      .id(folder.root)
    } else {
      VaultHome(recent: recent, current: nil, pick: choose, forget: forget, notice: feedback)
    }
  }

  private func missing(_ item: SavedFolder) -> some View {
    VStack(spacing: Tokens.fib21) {
      Text(item.name).textStyle(.noteTitle)
      Text("Folder not found. It may have been moved or renamed.")
        .multilineTextAlignment(.center).foregroundStyle(Colors.textMuted)
      FolderButton(title: "Find the Folder") { picking = true }
      Button("Remove from Recents") { forget(item); lost = nil }.foregroundStyle(Colors.text)
      Button("Cancel") { lost = nil }
    }
    .frame(maxWidth: 430)
    .padding(Tokens.marginIos)
  }

  private func takeChoice() {
    guard let choice else { return }
    self.choice = nil
    choose(choice)
  }

  private func saveSession(forLaunch: Bool = false) {
    guard let folder else { return }
    var session = navigation.session(in: folder)
    session.recent = navigation.recent
    guard let data = try? PropertyListEncoder().encode(session) else { return }
    UserDefaults.standard.set(data, forKey: sessionKey + session.folder)
    if forLaunch { UserDefaults.standard.set(data, forKey: sessionKey) }
  }

  private func savedSession(_ key: String) -> NoteTabs.Session? {
    guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
    return try? PropertyListDecoder().decode(NoteTabs.Session.self, from: data)
  }

  private func choose(_ next: VaultChoice) {
    loading?.cancel()
    loading = nil
    failure = nil
    switch next {
    case .home:
      saveSession()
      UserDefaults.standard.removeObject(forKey: sessionKey)
      folder?.cancel()
      folder = nil
      first = nil
      navigation = ReaderNavigation()
    case .browse: picking = true
    case .documentation:
      if folder?.provider.embedded == nil { openDocumentationVault() }
    case .recent(let item):
      if item.id != folder?.root.standardizedFileURL.path { resolve(item) }
    }
  }

  private func forget(_ item: SavedFolder) {
    let remaining = SavedFolder.recent.filter { $0.id != item.id }
    do {
      try SavedFolder.save(remaining)
      recent = remaining
      UserDefaults.standard.removeObject(forKey: sessionKey + item.id)
      removed = item.id
    } catch { failure = "Couldn’t save Recents." }
  }

  private func openWindowNote() {
    guard folder == nil, loading == nil else { return }
    if let session = savedSession(sessionKey) {
      if session.folder == OpenFolder.documentationID {
        resume = session
        openDocumentationVault(nil)
        return
      }
      if let item = recent.first(where: { $0.id == session.folder }) {
        resolve(item, session: session)
        return
      }
    }
    guard let start else { return }
    if start.folder.isEmpty { openDocumentationVault(start.path); return }
    do {
      open(try SavedFolder.resolve(start.folder), path: start.path)
    } catch { failure = SavedFolder.recovery(for: error) ?? "Folder not found." }
  }

  private func receive(_ url: URL, external: Bool) {
    let names = recent.map(\.name) + ["Documentation"]
    switch incomingLink(url: url.absoluteString, knownVaults: names) {
    case .openNote(let name, let path):
      let destination = NoteLink(vault: name, path: path)
      if let folder, destination.targets(folder), currentFile == path { return }
      if external { pending = destination } else { accept(destination) }
    case .launch: break
    case .unknownVault: failure = "Open this vault first."
    case .invalid: failure = "This Datalith link couldn’t be opened."
    }
  }

  private func accept(_ destination: NoteLink) {
    if folder == nil { follow(destination) } else { link = destination }
  }

  private func follow(_ destination: NoteLink) {
    link = nil
    if let folder, destination.targets(folder) { return }
    if let item = recent.first(where: { $0.name == destination.vault }) {
      resolve(item, path: destination.path)
    } else { openDocumentationVault(destination.path) }
  }

  private func resolve(_ item: SavedFolder, path: String? = nil, session: NoteTabs.Session? = nil) {
    do {
      let url = try item.resolve()
      resume = session
      open(url, replacing: item, path: path)
    } catch {
      if let message = SavedFolder.recovery(for: error) { failure = message }
      else { lost = item }
    }
  }

  private func openDocumentationVault(_ path: String? = "Welcome.md") {
    load(OpenFolder.documentationID, replacing: nil, path: path) { _ in try await OpenFolder.documentation() }
  }

  private func open(_ url: URL, replacing item: SavedFolder? = nil, path: String? = nil) {
    load(url.standardizedFileURL.path, replacing: item, path: path) { priority in
      let provider = try FolderProvider(root: url)
      return try await OpenFolder(root: url, provider: provider, streamDownloads: provider.external, priority: priority)
    }
  }

  private func load(_ key: String, replacing item: SavedFolder?, path: String?,
    operation: @escaping @Sendable ([String]) async throws -> OpenFolder) {
    loading?.cancel()
    lost = nil
    failure = nil
    let session = path == nil ? resume ?? savedSession(sessionKey + key) : nil
    let priority = path.map { [$0] } ?? session?.priority ?? []
    resume = nil
    loading = Task {
      let result = await Task.detached(priority: .userInitiated) { try await operation(priority) }.result
      do {
        var next = try result.get()
        guard !Task.isCancelled else { next.cancel(); return }
        let restoring = Task.detached(priority: .userInitiated) { [next] in
          session?.restore(in: next) ?? NoteTabs()
        }
        if session != nil { await next.seed() }
        let tabs = await restoring.value
        guard !Task.isCancelled else { next.cancel(); return }
        saveSession()
        folder?.cancel()
        navigation = ReaderNavigation(tabs: tabs, barsHidden: session?.barsHidden ?? false)
        loading = nil
        if !next.readOnly { remember(next, replacing: item) }
        first = next.readOnly ? path : nil
        link = next.readOnly ? nil : path.map { NoteLink(vault: next.root.lastPathComponent, path: $0) }
        folder = next
      } catch {
        guard !Task.isCancelled else { return }
        loading = nil
        if let item { lost = item } else { failure = "This folder couldn’t be opened." }
      }
    }
  }

  private func remember(_ folder: OpenFolder, replacing item: SavedFolder?) {
    do {
      let saved = try SavedFolder(folder.root, cloud: folder.provider.inICloud)
      recent = [saved] + SavedFolder.recent.filter { previous in
        guard previous.id != item?.id, previous.id != saved.id else { return false }
        let currentPath = try? previous.resolve().standardizedFileURL.path
        return currentPath != saved.id
      }
      try SavedFolder.save(recent)
    } catch { failure = "This folder couldn’t be added to Recents." }
  }
}
