import SwiftUI
#if SHARE_TESTS
@testable import DatalithDuo
#endif

@Observable @MainActor final class ShareDraft {
  let recent: [SavedFolder]
  private let defaults: UserDefaults

  init(recent: [SavedFolder] = SavedFolder.recent, defaults: UserDefaults = .standard) {
    self.recent = recent
    self.defaults = defaults
  }

  var inboxVault: SavedFolder? { recent.first { $0.id == last?["vault"] } ?? recent.first }
  private(set) var item: IncomingShare?
  private(set) var saving = false
  private(set) var saved = false
  private(set) var failure: String?
  private(set) var folders = [""]
  private(set) var destination: SavedFolder?
  private(set) var folder = ""
  private(set) var title = ""
  private(set) var caption = ""
  private var vault: MobileVault?
  private var editedTitle = false
  private var choseFolder = false
  private(set) var readingPage = false

  var changed: Bool {
    guard let item else { return editedTitle }
    return title != item.title || caption != item.text
  }

  var problem: String? { invalidNameText(name: title) }

  private var contentReady: Bool { item != nil && !readingPage && !saving && problem == nil }
  var ready: Bool { contentReady && vault != nil }
  var inboxReady: Bool { contentReady && inboxVault != nil }

  func rename(_ name: String) { editedTitle = true; title = name }
  func describe(_ value: String) { caption = value }
  func select(_ path: String) { choseFolder = true; folder = path }

  func load(_ items: [NSExtensionItem]) async {
    do {
      let clip = try await IncomingShare.read(items)
      display(clip)
      guard let first = inboxVault else {
        failure = "Open a folder in Datalith Duo before sharing a note."
        return
      }
      if case .load = clip.page { readingPage = true }
      await open(first)
      if case let .load(url) = clip.page {
        defer { readingPage = false }
        if let page = await WebClipper().load(url) {
          display(page.includingSelection(from: clip))
        } else {
          item?.page = .linkOnly
        }
      }
    } catch { failure = "This item couldn’t be read. Files can be up to 20 MB." }
  }

  private var last: [String: String]? {
    defaults.dictionary(forKey: "lastShare") as? [String: String]
  }

  private func display(_ clip: IncomingShare) {
    item = clip
    if !editedTitle { title = clip.title }
    caption = clip.text
  }

  func open(_ choice: SavedFolder) async {
    destination = choice
    folder = ""
    folders = [""]
    choseFolder = false
    vault = nil
    failure = nil
    do {
      let (provider, next, paths) = try await Task.detached {
        let provider = try FolderProvider(root: choice.resolve())
        let vault = MobileVault(provider: provider, readOnly: false)
        return (provider, vault, try vault.entries().filter(\.folder).map(\.path))
      }.value
      guard destination == choice else { return }
      vault = next
      folders = [""] + paths
      let saved = last?["vault"] == choice.id ? last?["folder"] : nil
      if !choseFolder, let saved, folders.contains(saved) { folder = saved }
      // A provider can block this read, so the share never waits for it.
      Task { await offerInboxes(provider, for: next, saved: saved) }
    } catch {
      guard destination == choice else { return }
      failure = SavedFolder.recovery(for: error)
        ?? "The share extension can’t access this folder. Reopen it in Datalith Duo or choose another vault."
    }
  }

  private func offerInboxes(_ provider: FolderProvider, for current: MobileVault, saved: String?) async {
    let inboxes = await Task.detached { try? inboxFolders(source: provider) }.value ?? []
    guard vault === current, let first = inboxes.first else { return }
    folders = inboxes + folders.filter { !inboxes.contains($0) }
    if !choseFolder && !saving { folder = inboxes.first { $0 == saved } ?? first }
  }

  func save(inbox: Bool = false, _ complete: () -> Void) async {
    guard inbox ? inboxReady : ready, let item, let target = inbox ? inboxVault : destination else { return }
    saving = true
    failure = nil
    let preferred = last?["vault"] == target.id ? last?["folder"] : nil
    do {
      let path = try await Task.detached { [title, folder, caption, vault] in
        if inbox {
          let provider = try FolderProvider(root: target.resolve())
          let path = try provider.quickInbox(preferred: preferred)
          try item.save(in: MobileVault(provider: provider, readOnly: false), folder: path, title: title, caption: caption)
          return path
        }
        guard let vault else { throw VaultError.Unavailable }
        try item.save(in: vault, folder: folder, title: title, caption: caption)
        return folder
      }.value
      defaults.set(["vault": target.id, "folder": path], forKey: "lastShare")
      saved = true
      try? await Task.sleep(for: .milliseconds(1300))
      complete()
    } catch {
      failure = inbox ? "Couldn’t save to Inbox. Check the vault and its .datalith/folders.toml rules."
        : "Couldn’t save this note. Check its name and folder."
      saving = false
    }
  }
}
