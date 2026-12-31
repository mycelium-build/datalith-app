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
    let bounds = view.window?.bounds ?? view.bounds
    let insets = view.window?.safeAreaInsets ?? view.safeAreaInsets
    let duo = traitCollection.userInterfaceIdiom == .phone
      && (insets.left != insets.right || min(bounds.width, bounds.height) >= 560)
    let host = UIHostingController(rootView: root.environment(\.closeAtEnd, duo))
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

private struct ShareForm: View {
  let draft: ShareDraft
  let close: () -> Void
  let save: () -> Void
  private let tablet = UIDevice.current.userInterfaceIdiom == .pad

  var body: some View {
    if tablet {
      form
        .safeAreaInset(edge: .bottom, spacing: 0) {
          if !draft.saved { saveActions.padding(10) }
        }
        .ignoresSafeArea(.container, edges: .bottom)
    } else {
      form
    }
  }

  private var form: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: Tokens.fib13) {
          if draft.saved {
            Label("Saved", systemImage: "checkmark").textStyle(.uiStrong)
              .frame(maxWidth: .infinity)
              .onAppear { UIAccessibility.post(notification: .announcement, argument: "Saved") }
          } else if draft.item != nil || draft.failure == nil {
            Text("Title").textStyle(.uiStrong)
            field("Title", Binding(get: { draft.title }, set: draft.rename))
            if draft.item != nil, let error = draft.problem {
              Text(error).textStyle(.uiSecondary).foregroundStyle(Colors.danger)
            }
            if let item = draft.item {
              preview(item)
              if case .linkOnly = item.page {
                Text("Couldn’t read this page. Only the link will be saved. If you need to sign in, share the page from Safari.")
                  .textStyle(.uiSecondary).foregroundStyle(Colors.danger)
              }
            }
            if draft.item == nil || draft.readingPage { ProgressView() }
            destinations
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
      .safeAreaInset(edge: .bottom) {
        if !tablet && !draft.saved {
          saveActions.padding(.leading, Tokens.marginIos)
        }
      }
      .navigationTitle("New Note")
      .navigationBarTitleDisplayMode(.inline)
      .sheetClose(close)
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
        ForEach(draft.folders, id: \.self) { path in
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

  private var saveActions: some View {
    HStack(spacing: Tokens.fib8) {
      if let vault = draft.inboxVault {
        Button { Task { await draft.save(inbox: true, save) } } label: {
          VStack(spacing: Tokens.fib2) {
            Label("Inbox", systemImage: "tray.and.arrow.down").textStyle(.uiStrong)
            if vault != draft.destination { Text(vault.name).textStyle(.caption).lineLimit(1) }
          }
          .frame(minHeight: Tokens.rowIos)
        }
        .buttonStyle(.glass)
        .disabled(!draft.inboxReady)
        .accessibilityHint("Save to the inbox in \(vault.name)")
      }
      Group {
        if tablet { tabletSave }
        else { SheetSave(saving: draft.saving) { Task { await draft.save(save) } } }
      }
      .disabled(!draft.ready)
    }
  }

  private var tabletSave: some View {
    Button { Task { await draft.save(save) } } label: {
      HStack {
        if draft.saving { ProgressView() } else { PixelIcon(.check) }
        Text("Save").textStyle(.uiStrong)
      }
      .foregroundStyle(Colors.textOnAccent)
      .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
      .glassEffect(.regular.tint(draft.ready ? Colors.accent : Colors.textMuted).interactive(), in: .capsule)
      .contentShape(.capsule)
    }
    .buttonStyle(.plain)
  }
}
