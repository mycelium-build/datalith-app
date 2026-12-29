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
  @State private var loading: FolderLoad?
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
        if case .success(let url) = result { open(url, replacing: lost) }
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
    if let loading, folder == nil {
      loadingView(loading)
    } else if let lost {
      missing(lost)
    } else if let folder {
      FolderContents(folder: folder, navigation: navigation, initialFile: first, incoming: link,
        reading: { currentFile = $0 }, internalLink: { receive($0, external: false) }, follow: follow,
        openFolder: {
          recent = SavedFolder.recent
          switching = true
        })
      .id(folder.root)
      .disabled(loading != nil)
      .overlay {
        if let loading, loading.showProgress {
          loadingView(loading).background(Colors.surface, in: RoundedRectangle(cornerRadius: Tokens.fib13))
        }
      }
      .task(id: loading.map(ObjectIdentifier.init)) {
        guard let loading else { return }
        do { try await Task.sleep(for: .milliseconds(220)) } catch { return }
        loading.revealProgress()
      }
    } else {
      VaultHome(recent: recent, current: nil, pick: choose, forget: forget, notice: feedback)
    }
  }

  private func loadingView(_ load: FolderLoad) -> some View {
    VStack(spacing: Tokens.fib21) {
      Text(load.name).textStyle(.noteTitle)
      if let progress = load.cloud {
        Text(progress.iCloud ? "Downloading from iCloud" : "Downloading files").foregroundStyle(Colors.textMuted)
        ProgressView(value: Double(progress.done), total: Double(max(1, progress.total)))
        Group {
          if progress.total == 0 { Text("0 files") }
          else { Text("\(progress.done) of \(progress.total) files") }
        }.textStyle(.uiSecondary)
      } else {
        ProgressView()
      }
      Button("Cancel") {
        load.task?.cancel()
        loading = nil
      }.foregroundStyle(Colors.text)
    }
    .frame(maxWidth: 340)
    .padding(Tokens.marginIos)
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
    let session = navigation.session(in: folder)
    guard let data = try? PropertyListEncoder().encode(session) else { return }
    UserDefaults.standard.set(data, forKey: sessionKey + session.folder)
    if forLaunch { UserDefaults.standard.set(data, forKey: sessionKey) }
  }

  private func savedSession(_ key: String) -> NoteTabs.Session? {
    guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
    return try? PropertyListDecoder().decode(NoteTabs.Session.self, from: data)
  }

  private func choose(_ next: VaultChoice) {
    failure = nil
    switch next {
    case .home:
      saveSession()
      UserDefaults.standard.removeObject(forKey: sessionKey)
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
      if let item = recent.first(where: { $0.id == session.folder }), let url = try? item.resolve() {
        resume = session
        open(url, replacing: item)
        return
      }
    }
    guard let start else { return }
    if start.folder.isEmpty { openDocumentationVault(start.path); return }
    do {
      open(try SavedFolder.resolve(start.folder), path: start.path)
    } catch { failure = "Folder not found." }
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

  private func resolve(_ item: SavedFolder, path: String? = nil) {
    do { open(try item.resolve(), replacing: item, path: path) }
    catch { lost = item }
  }

  private func openDocumentationVault(_ path: String? = "Welcome.md") {
    load(FolderLoad(name: "Documentation"), replacing: nil, path: path) {
      try await OpenFolder.documentation()
    }
  }

  private func open(_ url: URL, replacing item: SavedFolder? = nil, path: String? = nil) {
    let request = FolderLoad(name: url.lastPathComponent)
    load(request, replacing: item, path: path) {
      let provider = try FolderProvider(root: url)
      if provider.inICloud {
        await request.progress(0, 0, iCloud: true)
      } else if !provider.local {
        try await provider.download { done, total in
          await request.progress(done, total, iCloud: provider.inICloud)
        }
      }
      return try await OpenFolder(root: url, provider: provider, streamDownloads: provider.inICloud)
    }
  }

  private func load(_ request: FolderLoad, replacing item: SavedFolder?, path: String?,
    operation: @escaping @Sendable () async throws -> OpenFolder) {
    loading?.task?.cancel()
    loading = request
    lost = nil
    failure = nil
    let launch = resume
    resume = nil
    let task = request.run(operation)
    Task {
      let result = await task.result
      guard loading === request else { return }
      do {
        let next = try result.get()
        let key = next.root.standardizedFileURL.path
        let session = path == nil ? launch ?? savedSession(sessionKey + key) : nil
        let tabs = await Task.detached { session?.restore(in: next) ?? NoteTabs() }.value
        guard loading === request else { return }
        saveSession()
        navigation = ReaderNavigation(tabs: tabs, barsHidden: session?.barsHidden ?? false)
        loading = nil
        if !next.readOnly { remember(next, replacing: item) }
        if let path, next.files[path] == nil { failure = "The linked file was not found." }
        first = path
        folder = next
      } catch {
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

@MainActor @Observable private final class FolderLoad {
  private(set) var showProgress = false
  func revealProgress() { showProgress = true }
  let name: String
  private(set) var task: Task<OpenFolder, Error>?
  private(set) var cloud: (done: Int, total: Int, iCloud: Bool)?

  init(name: String) { self.name = name }

  func progress(_ done: Int, _ total: Int, iCloud: Bool) {
    if iCloud || done < total || cloud != nil { cloud = (done, total, iCloud) }
  }

  func run(_ operation: @escaping @Sendable () async throws -> OpenFolder) -> Task<OpenFolder, Error> {
    let next = Task.detached(operation: operation)
    task = next
    return next
  }
}
