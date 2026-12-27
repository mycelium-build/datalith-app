import SwiftUI

extension EnvironmentValues {
  @Entry var editingNotice: FileMessage?
}

struct FileOperations: ViewModifier {
  let folder: OpenFolder
  let layout: PanelLayout
  let opened: Set<String>
  let editing: Bool
  let afterEditing: (@escaping () -> Void) -> Void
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
  @State private var notice: FileNotice?

  func body(content: Content) -> some View {
    content
      .environment(\.fileCommands, FileCommands(readOnly: folder.readOnly, perform: perform))
      .environment(\.editingNotice, editing ? message : nil)
      .task(id: notice?.id) {
        guard let notice, notice.undo == nil else { return }
        try? await Task.sleep(for: .seconds(5))
        if !Task.isCancelled { self.notice = nil }
      }
      .disabled(busy)
      .overlay { if busy { ProgressView() } }
      .sheet(item: $prompt, content: dialog)
      .alert("Delete “\(removing?.title ?? "")”?", isPresented: Binding(
        get: { removing != nil }, set: { if !$0 { removing = nil } }
      ), presenting: removing) { entry in
        Button("Delete", role: .destructive) { execute(.delete(entry)) }
        Button("Cancel", role: .cancel) {}
      }
    Color.clear
      .allowsHitTesting(false)
      .frame(width: layout.size.width, height: layout.size.height)
      .overlay(alignment: .bottom) {
        if !editing { message?.padding(.bottom, Tokens.fib13) }
      }
  }

  private var message: FileMessage? {
    guard let notice else { return nil }
    return FileMessage(message: notice.text, dismiss: { self.notice = nil },
      undo: notice.undo.map { option in { execute(.undo(option)) } })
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
      DestinationPicker(folder: folder, entry: entry, closeAtEnd: layout.column || (layout.split && !layout.tablet)) {
        execute(.move(entry, $0))
      }
    case .share(let url):
      ShareFile(url: url).onDisappear {
        if folder.provider.embedded != nil { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
      }
    }
  }

  private func perform(_ command: FileCommand) {
    switch command {
    case .copyPath(let entry): copy(entry.path)
    case .copyLink(let entry):
      if let link = datalithLink(vault: folder.root.lastPathComponent, path: entry.path) { copy(link) }
    case .share: afterEditing { run(command) }
    default: run(command)
    }
  }

  private func copy(_ text: String) {
    UIPasteboard.general.string = text
    notice = FileNotice(text: "Copied")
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
    case .readOnly: notice = FileNotice(text: "Documentation is read-only.")
    case .copyPath, .copyLink: break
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
    } catch { notice = FileNotice(text: "This file couldn’t be shared.") }
  }

  private func execute(_ operation: FileChange) {
    afterEditing { commit(operation) }
  }

  private func commit(_ operation: FileChange) {
    guard !busy else { return }
    busy = true
    notice = nil
    Task {
      defer { busy = false }
      do {
        let result = try await Task.detached { [folder, opened] in
          try operation.execute(in: folder, opened: opened)
        }.value
        complete(result)
        if let path = result.removed { notice = FileNotice(text: "Deleted “\(path)”", undo: result.undo) }
        if case .rename(let entry, _) = operation, let moved = result.moved {
          let name = (moved.new as NSString).lastPathComponent
          let count = result.linksUpdated
          let detail = count == 1 ? "Links updated in 1 file" : "Links updated in \(count) files"
          notice = FileNotice(text: "Renamed “\(entry.title)” to “\(name)” · \(detail)")
        }
        if let warning = result.warning { notice = FileNotice(text: warning) }
      } catch {
        let issue = error as? VaultError ?? .Unavailable
        notice = FileNotice(text: issue.message)
      }
    }
  }
}

private struct FileNotice: Identifiable {
  let id = UUID()
  let text: String
  var undo: UndoOption?
}

struct FileMessage: View {
  let message: String
  let dismiss: () -> Void
  var undo: (() -> Void)?

  var body: some View {
    HStack(spacing: Tokens.fib13) {
      Text(message).textStyle(.uiSecondary).lineLimit(4)
      if let undo { Button("Undo", action: undo).tint(Colors.accent) }
      Button(action: dismiss) { PixelIcon(.close, size: Tokens.iconSm) }.accessibilityLabel("Dismiss")
    }
    .padding(Tokens.fib13)
    .glassEffect(in: .rect(cornerRadius: Tokens.fib21))
    .padding(.horizontal, Tokens.fib13)
    .onAppear { UIAccessibility.post(notification: .announcement, argument: message) }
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
  let closeAtEnd: Bool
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
      .toolbar {
        ToolbarItem(placement: closeAtEnd ? .topBarTrailing : .topBarLeading) {
          Button { dismiss() } label: { PixelIcon(.close) }.accessibilityLabel("Close")
        }
      }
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
