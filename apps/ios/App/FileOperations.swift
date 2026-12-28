import SwiftUI

struct FileOperations: ViewModifier {
  let folder: OpenFolder
  let layout: PanelLayout
  let opened: Set<String>
  let editing: Bool
  let inDrawer: Bool
  let afterEditing: (@escaping () -> Void) -> Void
  let shared: () -> Void
  let newTab: (Entry) -> Void
  let complete: (FileChange.Result) -> Void

  private enum Prompt: Identifiable {
    case name(String, TextKey, Entry?)
    case move(Entry)
    case share(URL)
    var id: String {
      switch self {
      case .name: "name"
      case .move: "move"
      case .share: "share"
      }
    }
  }

  @State private var prompt: Prompt?
  @State private var removing: Entry?
  @State private var busy = false
  @State private var notices: [FileNotice] = []

  func body(content: Content) -> some View {
    content
      .environment(\.phoneWidth, layout.phone ? layout.size.width : 0)
      .environment(\.fileCommands, FileCommands(readOnly: folder.readOnly, perform: perform))
      .disabled(busy)
      .overlay { if busy { ProgressView() } }
      .sheet(item: $prompt, content: dialog)
      .alert("Delete “\(removing?.title ?? "")”?", isPresented: Binding(
        get: { removing != nil }, set: { if !$0 { removing = nil } }
      ), presenting: removing) { entry in
        Button("Delete", role: .destructive) { execute(.delete(entry)) }
        Button("Cancel", role: .cancel) {}
      }
      .modifier(FileMessagePlacement(layout: layout, editing: editing, inDrawer: inDrawer, message: message))
  }

  private var message: FileMessages? {
    guard !notices.isEmpty else { return nil }
    return FileMessages(notices: notices, dismiss: { id in
      notices.removeAll { $0.id == id }
    }, undo: { option in execute(.undo(option)) })
  }

  private func show(_ text: String, undo: UndoOption? = nil, error: Bool = false) {
    if notices.count == 3 { notices.removeFirst() }
    notices.append(FileNotice(text: text, undo: undo, error: error))
  }

  @ViewBuilder private func dialog(_ item: Prompt) -> some View {
    switch item {
    case .name(let parent, let kind, let entry):
      NamePrompt(kind: kind, entry: entry) { name in
        if let entry { execute(.rename(entry, name)) }
        else { execute(.create(parent, kind, name)) }
      }
      .presentationDetents([.height(195), .medium])
    case .move(let entry):
      DestinationPicker(folder: folder, entry: entry) {
        execute(.move(entry, $0))
      }
    case .share(let url):
      ShareFile(url: url).onDisappear {
        if folder.provider.embedded != nil { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        else { shared() }
      }
    }
  }

  private func perform(_ command: FileCommand) {
    switch command {
    case .notice(let message): show(message)
    case .copyCode(let source):
      UIPasteboard.general.string = source
      show("Code copied")
    case .copyDestination(let url):
      if url.scheme == "datalith-reader" {
        if let link = datalithLink(vault: folder.root.lastPathComponent, path: String(url.path(percentEncoded: false).dropFirst())) {
          copy(link + (url.fragment.map { "#" + $0 } ?? ""))
        }
      } else { copy(url.absoluteString) }
    case .openInTab(let url):
      if let entry = folder.files[String(url.path(percentEncoded: false).dropFirst())] {
        newTab(entry)
      }
    case .copyPath(let entry): copy(entry.path)
    case .copyLink(let entry):
      if let link = datalithLink(vault: folder.root.lastPathComponent, path: entry.path) { copy(link) }
    case .share: afterEditing { run(command) }
    default: run(command)
    }
  }

  private func copy(_ text: String) {
    UIPasteboard.general.string = text
    show("Copied")
  }

  private func run(_ command: FileCommand) {
    switch command {
    case .create(let parent, let kind): prompt = .name(parent, kind, nil)
    case .rename(let entry): prompt = .name(entry.parent, .rename, entry)
    case .move(let entry): prompt = .move(entry)
    case .duplicate(let entry): execute(.duplicate(entry))
    case .newTab(let entry): newTab(entry)
    case .share(let entry): share(entry)
    case .delete(let entry): removing = entry
    case let .toggle(entry, source, offset): execute(.toggle(entry, source, offset))
    case .readOnly: show("Documentation is read-only.")
    case .copyPath, .copyLink, .notice, .copyCode, .copyDestination, .openInTab: break
    }
  }

  private func share(_ entry: Entry) {
    guard folder.provider.embedded != nil else {
      prompt = .share(folder.root.appending(path: entry.path))
      return
    }
    do {
      let directory = URL.temporaryDirectory.appending(path: UUID().uuidString)
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let url = directory.appending(path: (entry.path as NSString).lastPathComponent)
      try folder.provider.read(path: entry.path).write(to: url)
      prompt = .share(url)
    } catch { show("This file couldn’t be shared.", error: true) }
  }

  private func execute(_ operation: FileChange) {
    afterEditing { commit(operation) }
  }

  private func commit(_ operation: FileChange) {
    guard !busy else { return }
    busy = true
    Task {
      defer { busy = false }
      do {
        let result = try await Task.detached { [folder, opened] in
          try operation.execute(in: folder, opened: opened)
        }.value
        complete(result)
        if case .undo(let restored) = operation {
          notices.removeAll { $0.undo?.id == restored.id }
        }
        if let path = result.removed { show("Deleted “\(path)”", undo: result.undo) }
        if case .rename(let entry, _) = operation, let moved = result.moved {
          let name = (moved.new as NSString).lastPathComponent
          let count = result.linksUpdated
          let detail = count == 1 ? "Links updated in 1 file" : "Links updated in \(count) files"
          show("Renamed “\(entry.title)” to “\(name)” · \(detail)")
        }
        if let warning = result.warning { show(warning, error: true) }
      } catch {
        let issue = error as? VaultError ?? .Unavailable
        show(issue.message, error: true)
      }
    }
  }
}

private struct NamePrompt: View {
  let kind: TextKey
  let entry: Entry?
  let submit: (String) -> Void
  @Environment(\.dismiss) private var dismiss
  @FocusState private var focused: Bool
  @State private var name = ""

  private var title: LocalizedStringKey {
    switch kind {
    case .newFolder: "New Folder"
    case .newNote: "New Note"
    case .newBase: "New Base"
    case .newTasks: "New Todo"
    default: "Rename"
    }
  }

  var body: some View {
    VStack(spacing: Tokens.fib13) {
      Text(title).textStyle(.uiStrong)
      HStack {
        TextField("Name", text: $name)
          .focused($focused)
          .autocorrectionDisabled()
          .onSubmit(confirm)
          .padding(Tokens.fib13)
          .background(Colors.surfaceControl, in: .capsule)
        Button(action: confirm) { PixelIcon(.check) }
          .buttonStyle(.glassProminent)
          .buttonBorderShape(.circle)
          .tint(Colors.accent)
          .accessibilityLabel("Confirm")
          .disabled(invalidNameText(name: name) != nil)
      }
      if !name.isEmpty, let reason = invalidNameText(name: name) {
        Text(reason).textStyle(.uiSecondary).foregroundStyle(Colors.danger)
      }
    }
    .padding(Tokens.marginIos)
    .onAppear {
      name = entry?.title ?? ""
      focused = true
    }
  }

  private func confirm() {
    guard invalidNameText(name: name) == nil else { return }
    dismiss()
    submit(name)
  }
}

private struct DestinationPicker: View {
  let folder: OpenFolder
  let entry: Entry
  let submit: (String) -> Void
  @Environment(\.dismiss) private var dismiss

  private var paths: [String] {
    [""] + folder.children.values.joined().filter {
      $0.folder && $0.path != entry.path && !$0.path.hasPrefix(entry.path + "/")
    }.map(\.path).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
  }

  var body: some View {
    NavigationStack {
      List(paths, id: \.self) { path in
        Button {
          dismiss()
          submit(path)
        } label: {
          HStack {
            PixelIcon(.folder)
            Text(path.isEmpty ? folder.root.lastPathComponent : path)
            Spacer()
            if entry.parent == path { PixelIcon(.check).foregroundStyle(Colors.accent) }
          }
        }.disabled(entry.parent == path)
      }
      .navigationTitle("Move “\(entry.title)”")
      .navigationBarTitleDisplayMode(.inline)
      .sheetClose()
    }
  }
}

private struct ShareFile: UIViewControllerRepresentable {
  let url: URL

  func makeUIViewController(context: Context) -> UIActivityViewController {
    UIActivityViewController(activityItems: [url], applicationActivities: nil)
  }

  func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
