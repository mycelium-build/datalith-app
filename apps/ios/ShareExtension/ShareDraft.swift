import SwiftUI
#if SHARE_TESTS
@testable import DatalithDuo
#endif

@Observable @MainActor final class ShareDraft {
  let recent = SavedFolder.recent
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

  var ready: Bool {
    item != nil && vault != nil && !readingPage && !saving && problem == nil
  }

  func rename(_ name: String) { editedTitle = true; title = name }
  func describe(_ value: String) { caption = value }
  func select(_ path: String) { choseFolder = true; folder = path }

  func load(_ items: [NSExtensionItem]) async {
    do {
      let clip = try await IncomingShare.read(items)
      display(clip)
      guard let first = recent.first else {
        failure = "Open a folder in Datalith Duo before sharing a note."
        return
      }
      if case .load = clip.page { readingPage = true }
      await open(recent.first { $0.id == last?["vault"] } ?? first)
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
    UserDefaults.standard.dictionary(forKey: "lastShare") as? [String: String]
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

  func save(_ complete: () -> Void) async {
    guard ready, let vault, let item, let destination else { return }
    saving = true
    failure = nil
    do {
      try await Task.detached { [title, folder, caption] in
        try item.save(in: vault, folder: folder, title: title, caption: caption)
      }.value
      UserDefaults.standard.set(["vault": destination.id, "folder": folder], forKey: "lastShare")
      saved = true
      try? await Task.sleep(for: .milliseconds(1300))
      complete()
    } catch {
      failure = "Couldn’t save this note. Check its name and folder."
      saving = false
    }
  }
}
