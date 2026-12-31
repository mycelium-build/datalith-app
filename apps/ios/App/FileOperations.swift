import SwiftUI

extension EnvironmentValues {
  @Entry var pendingChecks: [UInt32] = []
}

struct FileOperations: ViewModifier {
  let folder: OpenFolder
  let layout: PanelLayout
  let navigation: ReaderNavigation
  let editing: Bool
  let inDrawer: Bool
  /// Runs the first action if the current edit cannot be saved, the second once it is.
  let afterEditing: (@escaping () -> Void, @escaping () -> Void) -> Void
  let shared: () -> Void
  let newTab: (Entry) -> Void
  let complete: (FileChange.Result, [NoteTabs.Closed]) -> Void

  @State private var commands = FileCommands()
  @State private var moving: Entry?
  @State private var sharing: ShareFile?
  @State private var refusal: String?
  @State private var naming: FileNamePrompt?
  @State private var newName = ""
  @State private var removing: Entry?
  @State private var busy = false
  @State private var checks: [String: [UInt32]] = [:]
  @State private var notices: [FileNotice] = []

  private var fileTitleWidth: CGFloat {
    guard layout.phone || layout.duoBar, let entry = navigation.document?.entry else { return 0 }
    let buttons: CGFloat = entry.icon == "note" ? 1 : 2
    // Past this width, the system folds the title and the tools into its overflow menu.
    if layout.phone {
      // The widest iPhones have larger margins around the bar.
      return layout.size.width - 2 * Tokens.marginIos - buttons * (Tokens.barIos + Tokens.fib8) - Tokens.fib21
    }
    // With either panel open, keep the title in the reader, outside the system overflow menu.
    guard navigation.panel(layout) == nil else { return 0 }
    let trailing: CGFloat = 221
    let tools: CGFloat = editing || entry.icon == "image" ? 0 : buttons * Tokens.barIos + (buttons - 1) * Tokens.fib2 + Tokens.fib13
    return layout.size.width - 82 - trailing - Tokens.barIos - tools - Tokens.fib13
  }

  func body(content: Content) -> some View {
    content
      .environment(\.fileTitleWidth, fileTitleWidth)
      .environment(\.pendingChecks, checks[navigation.document?.entry.path ?? ""] ?? [])
      .environment(\.fileCommands, commands.update(readOnly: folder.readOnly, perform: perform))
      .disabled(busy)
      .overlay { if busy { ProgressView() } }
      .sheet(isPresented: Binding(
        get: { moving != nil }, set: { if !$0 { moving = nil } }
      ), onDismiss: { refusal = nil }) {
        if let moving {
          DestinationPicker(folder: folder, entry: moving, waiting: busy, refusal: $refusal) {
            execute(.move(moving, $0))
          }
        }
      }
      .popover(item: $sharing) { file in
        file.onDisappear {
          if folder.provider.embedded != nil { try? FileManager.default.removeItem(at: file.url.deletingLastPathComponent()) }
          else { shared() }
        }
      }
      .alert(naming?.title ?? "", isPresented: Binding(
        get: { naming != nil }, set: { if !$0 { naming = nil } }
      ), presenting: naming) { action in
        TextField("Name", text: $newName).autocorrectionDisabled()
        Button("Cancel", role: .cancel) {}
        Button(action.confirmation) {
          if let change = action.change(newName) { execute(change) }
        }
        .keyboardShortcut(.defaultAction)
        .disabled(invalidNameText(name: newName) != nil)
      } message: { _ in
        if !newName.isEmpty, let reason = invalidNameText(name: newName) { Text(reason) }
      }
      .alert("Delete “\(removing?.title ?? "")”?", isPresented: Binding(
        get: { removing != nil }, set: { if !$0 { removing = nil } }
      ), presenting: removing) { entry in
        Button("Delete", role: .destructive) { execute(.delete(entry)) }
        Button("Cancel", role: .cancel) {}
      }
      .environment(\.editingNotice, editing ? message : nil)
      .environment(\.drawerNotice, inDrawer ? message : nil)
      .environment(\.pageNotice, editing || inDrawer ? nil : message)
  }

  private var message: FileMessages? {
    guard !notices.isEmpty else { return nil }
    return FileMessages(notices: notices, dismiss: { id in
      notices.removeAll { $0.id == id }
    }, undo: { operation, item in execute(operation, undoing: item) })
  }

  private func show(_ text: String, undo: FileChange? = nil, closed: [NoteTabs.Closed] = [], error: Bool = false) {
    if notices.count == 3 { notices.removeFirst() }
    notices.append(FileNotice(text: text, undo: undo, closed: closed, error: error))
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
    case .share: afterEditing({}) { run(command) }
    default: run(command)
    }
  }

  private func copy(_ text: String) {
    UIPasteboard.general.string = text
    show("Copied")
  }

  private func run(_ command: FileCommand) {
    switch command {
    case .create(let parent, let kind):
      newName = ""
      naming = .create(parent, kind)
    case .rename(let entry):
      newName = entry.title
      naming = .rename(entry)
    case .move(let entry): moving = entry
    case .duplicate(let entry): execute(.duplicate(entry))
    case .newTab(let entry): newTab(entry)
    case .share(let entry): share(entry)
    case .delete(let entry):
      if entry.folder && folder.children[entry.path]?.isEmpty == false { removing = entry }
      else { execute(.delete(entry)) }
    case let .toggle(entry, source, offset): toggle(entry, source, offset)
    case .readOnly: show("Documentation is read-only.")
    case .copyPath, .copyLink, .notice, .copyCode, .copyDestination, .openInTab: break
    }
  }

  // Checkmarks change a single byte. Further taps still address the same offsets while a save runs.
  private func toggle(_ entry: Entry, _ source: String, _ offset: UInt32) {
    let path = entry.path
    checks[path, default: []].append(offset)
    Feedback.tick()
    guard checks[path]?.count == 1 else { return }
    Task {
      // Removing the pending marks on failure reveals the last successful save.
      defer { checks[path] = nil }
      var previous = source
      do {
        while let batch = checks[path], !batch.isEmpty {
          let note = try await Task.detached { [folder, previous] in
            var text = previous
            for offset in batch {
              guard let next = toggleCheckbox(source: text, offset: offset) else { throw VaultError.Unavailable }
              text = next
            }
            try folder.vault.save(path: path, expected: previous, data: text)
            return NoteSource(text, path: path, catalog: folder.catalog, editable: true)
          }.value
          checks[path]?.removeFirst(batch.count)
          navigation.update(OpenDocument(entry: entry, content: .note(note), headings: note.headings))
          previous = note.text
        }
      } catch {
        show(((error as? VaultError) ?? .Unavailable).message, error: true)
      }
    }
  }

  private func share(_ entry: Entry) {
    guard folder.provider.embedded != nil else {
      sharing = ShareFile(url: folder.root.appending(path: entry.path))
      return
    }
    do {
      let directory = URL.temporaryDirectory.appending(path: UUID().uuidString)
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let url = directory.appending(path: (entry.path as NSString).lastPathComponent)
      try folder.provider.read(path: entry.path).write(to: url)
      sharing = ShareFile(url: url)
    } catch { show("This file couldn’t be shared.", error: true) }
  }

  private func execute(_ operation: FileChange, undoing notice: FileNotice? = nil) {
    // The editor explains why it could not save. Leave it in view.
    afterEditing({ moving = nil }) { commit(operation, undoing: notice) }
  }

  private func commit(_ operation: FileChange, undoing notice: FileNotice?) {
    guard !busy else { return }
    busy = true
    refusal = nil
    Task {
      defer { busy = false }
      do {
        let closed = notice?.closed ?? []
        let opened = navigation.tabs.opened.union(closed.map(\.path))
        let result = try await Task.detached { [folder, opened] in
          try operation.execute(in: folder, opened: opened)
        }.value
        moving = nil
        report(operation, result, undoing: notice)
        complete(result, closed)
      } catch {
        let message = (error as? VaultError ?? .Unavailable).message
        if moving == nil { show(message, error: true) } else { refuse(message) }
      }
    }
  }

  private func refuse(_ message: String) {
    refusal = message
    Feedback.reject()
    UIAccessibility.post(notification: .announcement, argument: message)
  }

  private func report(_ operation: FileChange, _ result: FileChange.Result, undoing notice: FileNotice?) {
    notices.removeAll { item in
      if case .move(let file, _) = item.undo { return result.destination(file.path) != file.path }
      return item.id == notice?.id
    }
    if let path = result.removed {
      show("Deleted “\(path)”", undo: result.undo.map(FileChange.undo), closed: navigation.closing(result))
    }
    if case .move(let entry, let parent) = operation, let moved = result.moved, notice == nil {
      let name = parent.isEmpty ? folder.root.lastPathComponent : (parent as NSString).lastPathComponent
      let current = result.folder.children[parent]?.first { $0.path == moved.new }
      show("“\(entry.title)” is in \(name)", undo: current.map { .move($0, entry.parent) })
    }
    if case .rename(let entry, _) = operation, let moved = result.moved {
      let name = (moved.new as NSString).lastPathComponent
      let count = result.linksUpdated
      let detail = count == 1 ? "Links updated in 1 file" : "Links updated in \(count) files"
      show("Renamed “\(entry.title)” to “\(name)” · \(detail)")
    }
    if let warning = result.warning { show(warning, error: true) }
  }
}

enum FileNamePrompt {
  case create(String, TextKey)
  case rename(Entry)

  var title: LocalizedStringKey {
    switch self {
    case .rename: "Rename"
    case .create(_, .newFolder): "New Folder"
    case .create(_, .newNote): "New Note"
    case .create(_, .newBase): "New Base"
    case .create(_, .newTasks): "New Task List"
    case .create: "New File"
    }
  }

  var confirmation: LocalizedStringKey {
    switch self {
    case .create: "Create"
    case .rename: "Rename"
    }
  }

  func change(_ name: String) -> FileChange? {
    guard invalidNameText(name: name) == nil else { return nil }
    switch self {
    case let .create(parent, kind): return .create(parent, kind, name)
    case .rename(let entry): return name == entry.title ? nil : .rename(entry, name)
    }
  }
}

private struct DestinationPicker: View {
  let folder: OpenFolder
  let entry: Entry
  let waiting: Bool
  @Binding var refusal: String?
  let submit: (String) -> Void

  @State private var selected: String?
  @State private var expanded: Set<String> = []
  @State private var query = ""
  @FocusState private var finding: Bool

  private var rows: [FileTree.Row] {
    let folders = folder.children.mapValues { $0.filter(\.folder) }
    let open = query.isEmpty ? expanded : Set(folders.keys)
    return FileTree.rows(in: folders, expanded: open).filter {
      query.isEmpty || $0.entry.title.localizedStandardContains(query)
    }
  }

  var body: some View {
    NavigationStack {
      ScrollView {
        LazyVStack(spacing: 0) {
          let root = folder.root.lastPathComponent
          if query.isEmpty || root.localizedStandardContains(query) {
            row("", title: root, depth: 0)
          }
          ForEach(rows) { item in
            row(item.id, title: item.entry.title, depth: query.isEmpty ? item.depth + 1 : 0)
          }
        }.padding(.horizontal, Tokens.marginIos)
      }
      .safeAreaBar(edge: .top, spacing: 0) {
        if let refusal {
          Text(refusal).textStyle(.uiSecondary).foregroundStyle(Colors.danger)
            .padding(.horizontal, Tokens.marginIos)
            .padding(.bottom, Tokens.fib8)
        }
      }
      .folderActionBar(editing: finding) { _ in
        HStack {
          PixelIcon(.search)
          TextField("Find a Folder", text: $query, prompt: Text("Find a Folder").foregroundStyle(Colors.textMuted))
            .focused($finding)
            .autocorrectionDisabled().textInputAutocapitalization(.never)
          if !query.isEmpty {
            Button { query = "" } label: { PixelIcon(.close, size: Tokens.iconSm) }
              .accessibilityLabel("Clear")
          }
        }
        .padding(.horizontal, Tokens.fib13)
        .frame(minHeight: Tokens.rowIos)
        .glassEffect()
        .padding(.top, Tokens.fib13)
      }
      .navigationTitle("Move “\(entry.title)”")
      .navigationBarTitleDisplayMode(.inline)
      .sheetClose()
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button {
            if let selected { submit(selected) }
          } label: { PixelIcon(.check) }
          .accessibilityLabel("Move")
          .disabled(waiting || selected == nil)
          .buttonStyle(.glassProminent).tint(Colors.accent)
        }
      }
      .onAppear { expand(entry.parent) }
    }
  }

  private func expand(_ path: String) {
    var ancestor = path
    while !ancestor.isEmpty {
      expanded.insert(ancestor)
      ancestor = (ancestor as NSString).deletingLastPathComponent
    }
  }

  private func row(_ path: String, title: String, depth: Int) -> some View {
    let parent = (path as NSString).deletingLastPathComponent
    let open = expanded.contains(path)
    let here = path == entry.parent
    let nested = path == entry.path || path.hasPrefix(entry.path + "/")
    return HStack(spacing: 0) {
      Button {
        refusal = nil
        selected = path
        expand(path)
      } label: {
        HStack {
          PixelIcon(open ? .folderOpen : .folder)
          VStack(alignment: .leading) {
            Text(title)
            if !query.isEmpty && !parent.isEmpty { Text(parent).textStyle(.uiSecondary) }
          }
          Spacer()
          if here { Text("Here").textStyle(.uiSecondary) }
          if selected == path { PixelIcon(.check).foregroundStyle(Colors.accent) }
        }
        .padding(.leading, CGFloat(min(depth, 6)) * Tokens.fib21)
        .frame(minHeight: Tokens.rowDrawer)
        .contentShape(Rectangle())
      }
      .disabled(here || nested)
      if !path.isEmpty && query.isEmpty && folder.children[path]?.contains(where: \.folder) == true {
        Button {
          if open { expanded.remove(path) } else { expanded.insert(path) }
        } label: {
          PixelIcon(open ? .chevronDown : .chevronRight, size: Tokens.iconSm)
            .frame(width: Tokens.rowIos, height: Tokens.rowIos)
        }.accessibilityLabel(open ? "Collapse \(title)" : "Expand \(title)")
      }
    }
    .buttonStyle(TouchStyle())
    .background(selected == path ? Colors.selection : .clear)
  }
}

private struct ShareFile: UIViewControllerRepresentable, Identifiable {
  var id: URL { url }
  let url: URL

  func makeUIViewController(context: Context) -> UIActivityViewController {
    UIActivityViewController(activityItems: [url], applicationActivities: nil)
  }

  func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
