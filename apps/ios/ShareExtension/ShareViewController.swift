import SwiftUI

final class ShareViewController: UIViewController, UIAdaptivePresentationControllerDelegate {
  private let draft = ShareDraft()
  private var presented = false

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard !presented, let context = extensionContext else { return }
    presented = true
    start(dataDir: URL.applicationSupportDirectory.path)
    let items = context.inputItems.compactMap { $0 as? NSExtensionItem }
    let root = ShareForm(draft: draft, close: { [weak self] in self?.close() }, save: {
      context.completeRequest(returningItems: nil)
    })
    let host = UIHostingController(rootView: root)
    host.modalPresentationStyle = .pageSheet
    host.sheetPresentationController?.prefersGrabberVisible = true
    host.presentationController?.delegate = self
    present(host, animated: true)
    Task { await draft.load(items) }
  }

  func presentationControllerShouldDismiss(_ controller: UIPresentationController) -> Bool {
    !draft.changed && !draft.saving
  }

  func presentationControllerDidAttemptToDismiss(_ controller: UIPresentationController) { close() }

  func presentationControllerDidDismiss(_ controller: UIPresentationController) { cancel() }

  private func close() {
    guard !draft.saving else { return }
    guard draft.changed else { cancel(); return }
    let alert = UIAlertController(title: "Discard this note?", message: nil, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "Keep Editing", style: .cancel))
    alert.addAction(UIAlertAction(title: "Discard", style: .destructive) { [weak self] _ in self?.cancel() })
    presentedViewController?.present(alert, animated: true)
  }

  private func cancel() { extensionContext?.cancelRequest(withError: CocoaError(.userCancelled)) }
}

@Observable @MainActor private final class ShareDraft {
  let recent = SavedFolder.recent
  private(set) var item: IncomingShare?
  private(set) var saving = false
  private(set) var failure: String?
  private(set) var folders: [String] = []
  private(set) var destination: SavedFolder?
  private(set) var folder = ""
  private(set) var title = ""
  private(set) var caption = ""
  private var vault: MobileVault?

  var changed: Bool {
    guard let item else { return false }
    return title != item.title || caption != item.text
  }

  var ready: Bool {
    item != nil && vault != nil && !saving && !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  func rename(_ name: String) { title = name }
  func describe(_ value: String) { caption = value }
  func select(_ path: String) { folder = path }

  func load(_ items: [NSExtensionItem]) async {
    do {
      let clip = try await IncomingShare.read(items)
      item = clip
      title = clip.title
      caption = clip.text
      guard let first = recent.first else {
        failure = "Open a folder in Datalith Duo before sharing a note."
        return
      }
      await open(first)
    } catch { failure = "This item couldn’t be read. Files can be up to 20 MB." }
  }

  func open(_ choice: SavedFolder) async {
    destination = choice
    folder = ""
    folders = []
    vault = nil
    failure = nil
    do {
      let (next, paths) = try await Task.detached {
        let provider = try FolderProvider(root: choice.resolve())
        let vault = MobileVault(provider: provider, readOnly: false)
        return (vault, try vault.entries().filter(\.folder).map(\.path))
      }.value
      guard destination == choice else { return }
      vault = next
      folders = paths
    } catch {
      if destination == choice { failure = "Open this folder again in Datalith Duo." }
    }
  }

  func save(_ complete: () -> Void) async {
    guard ready, let vault, let item else { return }
    saving = true
    failure = nil
    do {
      try await Task.detached { [title, folder, caption] in
        try item.save(in: vault, folder: folder, title: title, caption: caption)
      }.value
      complete()
    } catch {
      failure = "Couldn’t save this note. Check its name and folder."
      saving = false
    }
  }
}

private struct ShareForm: View {
  let draft: ShareDraft
  let close: () -> Void
  let save: () -> Void

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: Tokens.fib13) {
          if let item = draft.item {
            Text("Title").textStyle(.uiStrong)
            field("Title", Binding(get: { draft.title }, set: draft.rename))
            preview(item)
            destinations
          } else if draft.failure == nil {
            ProgressView()
          }
          if let message = draft.failure {
            Text(message).foregroundStyle(Colors.danger)
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Tokens.marginIos)
      }
      .scrollDismissesKeyboard(.interactively)
      .background(Colors.surface)
      .safeAreaInset(edge: .bottom) { confirm }
      .navigationTitle("New Note")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(action: close) { PixelIcon(.close) }.accessibilityLabel("Close")
        }
      }
      .disabled(draft.saving)
      .foregroundStyle(Colors.text)
      .tint(Colors.text)
      .textStyle(.ui)
    }
  }

  private func field(_ label: String, _ value: Binding<String>) -> some View {
    TextField(label, text: value, axis: .vertical)
      .padding(Tokens.fib13)
      .background(Colors.surfaceControl, in: .rect(cornerRadius: Tokens.fib13))
  }

  @ViewBuilder private func preview(_ item: IncomingShare) -> some View {
    if let file = item.attachment {
      HStack(spacing: Tokens.fib13) {
        if file.isImage, let image = UIImage(data: file.bytes) {
          Image(uiImage: image).resizable().scaledToFit().frame(width: 96, height: 56)
        } else { PixelIcon(.file) }
        Text(file.name).foregroundStyle(Colors.textMuted)
      }
      if !file.isText { field("Caption", Binding(get: { draft.caption }, set: draft.describe)) }
    } else {
      HStack(spacing: Tokens.fib13) {
        PixelIcon(item.text.hasPrefix("http") ? .link : .note)
        Text(verbatim: item.text).lineLimit(5)
      }
      .padding(.vertical, Tokens.fib13)
      .foregroundStyle(Colors.textMuted)
    }
  }

  @ViewBuilder private var destinations: some View {
    if let selected = draft.destination {
      Divider()
      Menu {
        ForEach(draft.recent) { item in
          Button { Task { await draft.open(item) } } label: {
            if item == selected { Label(item.name, systemImage: "checkmark") } else { Text(item.name) }
          }
        }
      } label: { destination("Vault", selected.name) }
      Divider()
      Menu {
        ForEach([""] + draft.folders, id: \.self) { path in
          Button(path.isEmpty ? "/" : path) { draft.select(path) }
        }
      } label: { destination("Folder", draft.folder.isEmpty ? "/" : draft.folder) }
    }
  }

  private func destination(_ label: String, _ value: String) -> some View {
    HStack {
      Text(label)
      Spacer()
      Text(value).foregroundStyle(Colors.textMuted)
      PixelIcon(.chevronDown, size: Tokens.iconSm)
    }
    .contentShape(Rectangle())
    .frame(minHeight: Tokens.rowIos)
  }

  private var confirm: some View {
    Button { Task { await draft.save(save) } } label: {
      HStack {
        if draft.saving { ProgressView() } else { PixelIcon(.check) }
        Text("Save").textStyle(.uiStrong)
      }
      .foregroundStyle(Colors.textOnAccent)
      .frame(maxWidth: .infinity, minHeight: Tokens.actionLg)
    }
    .buttonStyle(.glassProminent)
    .tint(Colors.accent)
    .disabled(!draft.ready)
    .padding(Tokens.marginIos)
  }
}
