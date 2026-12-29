import SwiftUI

struct TaskScreen: View {
  let entry: Entry
  let source: String
  let folder: OpenFolder
  let layout: PanelLayout
  let tabletToolbar: NoteToolbar?
  let top: CGFloat
  let hideBars: (Bool) -> Void
  let updated: (OpenDocument) -> Void
  private var doneLast: Bool { Preferences.shared.flag("doneLast") }
  @Environment(\.passage) private var passage
  @State private var lit: UInt64?
  @State private var position = ScrollPosition(idType: UInt64.self)
  let filters: TaskFilters
  let setFilters: (TaskFilters) -> Void
  @State private var filtering = false
  @State private var collapsed: Set<UInt64> = []
  @State private var editing: TaskRow?
  @State private var adding = false
  @State private var draft = NewTask()
  private var storedDraft: FileDraft<NewTask> { FileDraft(folder, entry) }
  @State private var inserted: UInt64?
  @State private var glowing = false
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var writes = TaskWrites()
  private var current: String { writes.pending ?? source }
  private struct Removed: Identifiable {
    let id = UUID()
    let created = ContinuousClock.now
    let title: String
    let change: TaskDeletion
  }

  @State private var deleted: [Removed] = []
  @State private var failure: String?
  @State private var finding = false
  @State private var query = ""

  private var tags: [String] {
    Array(Set(current.split(whereSeparator: \.isWhitespace).filter {
      $0.hasPrefix("+") || $0.hasPrefix("@")
    }.map(String.init))).sorted()
  }

  var body: some View {
    let list = filters.list(current, collapsed: collapsed, query: query, doneLast: doneLast)
    ScrollView {
      rows(list)
    }
    .overlay {
      if adding { Color.clear.contentShape(Rectangle()).onTapGesture { adding = false } }
    }
    .onAppear {
      if let saved = storedDraft.read() {
        draft = saved
        adding = true
      }
    }
    .onChange(of: draft) { _, value in
      if value == NewTask() { storedDraft.clear() } else { storedDraft.save(value) }
    }
    .scrollPosition($position)
    .task(id: inserted) { await showNewTask() }
    .onScrollGeometryChange(for: CGFloat.self) { $0.contentInsets.bottom } action: { _, _ in
      if glowing, let inserted { position.scrollTo(id: inserted, anchor: .center) }
    }
    .task(id: passage) {
      if let passage { await reveal(passage) }
    }
    .contentMargins(.top, top, for: .scrollContent)
    .modifier(DocumentScroll(phone: layout.phone, searchTop: !finding ? top : nil, hideBars: hideBars) { finding = true })
    .safeAreaInset(edge: .bottom) { bottom }
    .documentTools(layout, tabletToolbar) { tools }
    .preference(key: FileEditorBusy.self, value: editing != nil || adding || filtering || writes.pending != nil)
    .sheet(isPresented: Binding(get: { editing != nil }, set: { if !$0 { editing = nil } })) {
      if let row = editing {
        TaskEditSheet(row: row, source: { current }, save: edit, remove: remove)
        .alert("Couldn’t Save Task", isPresented: errorAlert) { retry } message: { Text(failure ?? "") }
      }
    }
    .onChange(of: failure) { if failure != nil { Feedback.reject() } }
    .alert("Couldn’t Save Task", isPresented: editing == nil ? errorAlert : .constant(false)) { retry } message: {
      Text(failure ?? "")
    }
  }

  private func rows(_ list: TaskList) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      if finding {
        FindInView(query: $query) { finding = false }.padding(.bottom, Tokens.fib13)
      }
      FileTitle(entry: entry, spacing: 0)
      header(list)
      if list.rows.isEmpty {
        Text("No tasks found.").foregroundStyle(Colors.textMuted).padding(.vertical, Tokens.fib13)
      }
      LazyVStack(alignment: .leading, spacing: 0) {
        ForEach(list.rows.map { IdentifiedTask(row: $0, id: writes.id(for: $0.line)) }) { task in
          let row = task.row
          TaskLine(row: row, collapsed: collapsed.contains(row.line),
            toggle: { toggle(row) },
            edit: { editing = row },
            fold: { if !collapsed.insert(row.line).inserted { collapsed.remove(row.line) } })
            .disabled(folder.readOnly || adding)
            .background(glowing && inserted == task.id ? Colors.accent.opacity(0.25) : .clear)
            .passageHighlight(lit == row.line)
            .id(task.id)
        }
      }
      .scrollTargetLayout()
    }
    .animation(reduceMotion ? nil : Feedback.shift, value: filters)
    .animation(reduceMotion ? nil : Feedback.shift, value: current)
    .animation(reduceMotion ? nil : Feedback.shift, value: collapsed)
    .padding(.horizontal, Tokens.marginIos)
    .padding(.bottom, layout.insets.bottom + Tokens.fib13 + (inserted == nil ? 0 : layout.size.height / 2))
    .frame(maxWidth: Tokens.measure)
  }

  private func reveal(_ hit: Passage) async {
    setFilters(TaskFilters())
    collapsed.removeAll()
    query = ""
    finding = false
    let list = TaskFilters().list(current, collapsed: [], query: "", doneLast: doneLast)
    let target = hit.task(in: current, rows: list.rows)
    await Task.yield()
    guard !Task.isCancelled else { return }
    lit = target
    if let target { position.scrollTo(id: writes.id(for: target), anchor: UnitPoint(x: 0.5, y: 0.35)) }
    else { position.scrollTo(edge: .top) }
    try? await Task.sleep(for: .milliseconds(563))
    if !Task.isCancelled { lit = nil }
  }

  @ViewBuilder private var retry: some View {
    if writes.failedSave {
      Button("Try Again") { if let pending = writes.pending { persist(pending) } }
      Button("Keep Editing", role: .cancel) {}
    }
  }

  private var errorAlert: Binding<Bool> {
    Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
  }

  @ViewBuilder private var tools: some View {
    Button { filtering = true } label: {
      FilterLabel(title: "Filter Tasks", active: filters != TaskFilters())
    }
    .popover(isPresented: $filtering) {
      let popover = layout.tablet || layout.split
      FilterTasks(filters: Binding(get: { filters }, set: setFilters), tags: tags)
        .presentationCompactAdaptation(popover ? .popover : .sheet)
        .presentationDetents([.height(420)])
        .presentationDragIndicator(popover ? .automatic : .visible)
        .onChange(of: filters) { Feedback.select() }
    }
    .accessibilityLabel("Filter Tasks")
    if !folder.readOnly {
      Button { adding.toggle() } label: { Label { Text("Add a Task") } icon: { PixelIcon(.todoPlus) } }
        .accessibilityLabel("Add a Task")
    }
  }

  @ViewBuilder private var bottom: some View {
    if adding {
      NewTaskForm(calendarBottom: layout.phone ? layout.insets.bottom : 0, tags: tags, draft: $draft, save: add, cancel: { draft = NewTask(); adding = false })
        .background(.regularMaterial)
        .padding(.bottom, layout.inputBottom)
        .frame(maxWidth: Tokens.measure)
    } else if !deleted.isEmpty {
      VStack(spacing: Tokens.fib5) {
        ForEach(deleted) { item in
          FileMessage(message: "Deleted “\(item.title)”", dismiss: { dismiss(item) }, undo: { restore(item) },
            created: item.created)
        }
      }
      .padding(.bottom, layout.insets.bottom + Tokens.fib8)
    }
  }

  private func dismiss(_ item: Removed) { deleted.removeAll { $0.id == item.id } }

  private func restore(_ item: Removed) {
    guard let next = undoTaskDeletion(source: current, deletion: item.change) else {
      failure = "The list changed. This task couldn’t be restored."
      return
    }
    dismiss(item)
    persist(next) { undoTaskDeletion(source: $0, deletion: item.change) }
  }

  @ViewBuilder private func header(_ list: TaskList) -> some View {
    if !list.parseErrors.isEmpty {
      Text("Unreadable lines: \(list.parseErrors.map { String($0 + 1) }.joined(separator: ", "))")
        .foregroundStyle(Colors.danger)
    }
    ScrollView(.horizontal) {
      HStack {
        Text(list.progress.replacingOccurrences(of: "complete", with: "done"))
          .textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
        if filters.status != .all {
          chip(filters.status == .completed ? "Done" : "To Do", clearing: \.status)
        }
        if !filters.priority.isEmpty { chip("Priority " + filters.priority, clearing: \.priority) }
        if !filters.project.isEmpty { chip(filters.project, clearing: \.project) }
        if !filters.context.isEmpty { chip(filters.context, clearing: \.context) }
        if filters.deadline != .all { chip(filters.deadline.rawValue, clearing: \.deadline) }
      }.frame(minHeight: Tokens.rowIos)
    }.scrollIndicators(.hidden)
  }

  private func chip<Value>(_ title: String, clearing key: WritableKeyPath<TaskFilters, Value>) -> some View {
    Button {
      var next = filters
      next[keyPath: key] = TaskFilters()[keyPath: key]
      setFilters(next)
    } label: {
      HStack {
        Text(title).textStyle(.uiSecondary)
        PixelIcon(.close, size: Tokens.iconSm)
      }
      .padding(Tokens.fib8)
      .foregroundStyle(Colors.textSelected)
      .background(Colors.tintSoft, in: Capsule())
      .frame(minWidth: Tokens.rowIos, minHeight: Tokens.rowIos)
      .contentShape(Rectangle())
    }
  }

  private func add(_ input: String, more: Bool) {
    let next = addTask(source: current, input: input)
    setFilters(TaskFilters(sort: filters.sort, reverse: filters.reverse))
    finding = false
    query = ""
    let line = UInt64(next.count(where: \.isNewline) - 1)
    persist(next) { addTask(source: $0, input: input) }
    inserted = writes.id(for: line)
    adding = more
    draft = NewTask()
  }

  private func showNewTask() async {
    guard let inserted else { return }
    glowing = true
    await Task.yield()
    guard !Task.isCancelled else { return }
    withAnimation(reduceMotion ? nil : .snappy) { position.scrollTo(id: inserted, anchor: .center) }
    do { try await Task.sleep(for: .seconds(1.6)) } catch { return }
    withAnimation(reduceMotion ? nil : Feedback.shift) { glowing = false }
  }

  private func toggle(_ row: TaskRow) {
    Feedback.tick()
    let fields = TaskFields(row: row, source: current)
    let today = TaskDate.today
    persist(toggleTask(source: current, line: row.line, today: today)) { source in
      guard let line = fields.line(in: source) else { return nil }
      return toggleTask(source: source, line: line, today: today)
    }
  }

  private func edit(_ fields: TaskFields, child: String) -> String? {
    let today = TaskDate.today
    func apply(_ source: String) -> String? {
      guard let next = fields.apply(to: source) else { return nil }
      guard !child.isEmpty else { return next }
      guard let line = fields.line(in: source) else { return nil }
      return addSubtask(source: next, line: line, today: today, description: child)
    }
    guard let next = apply(current) else { taskChanged(); return nil }
    persist(next, reapply: apply)
    return next
  }

  private func remove(_ fields: TaskFields) -> Bool {
    guard let change = fields.deletion(in: current) else { taskChanged(); return false }
    if deleted.count == 3 { deleted.removeFirst() }
    deleted.append(Removed(title: fields.row.description, change: change))
    editing = nil
    persist(change.source) { fields.deletion(in: $0)?.source }
    return true
  }

  private func taskChanged() {
    editing = nil
    failure = "The task changed or couldn’t be found. The list has been reloaded."
  }

  private func persist(_ next: String, reapply: ((String) -> String?)? = nil) {
    guard !folder.readOnly else { return }
    if current.count(where: \.isNewline) != next.count(where: \.isNewline) { collapsed.removeAll() }
    writes.submit(next, original: source, reapply: reapply, entry: entry, vault: folder.vault, updated: updated) { error in
      if !writes.failedSave {
        deleted.removeAll()
        collapsed.removeAll()
        taskChanged()
      } else {
        failure = ((error as? VaultError)?.message ?? error.localizedDescription) + " Your changes are still in this list."
      }
    }
  }
}

@MainActor @Observable
final class TaskWrites {
  private var lineIDs: [UInt64] = []
  private var nextID: UInt64 = 0

  func id(for line: UInt64) -> UInt64 {
    line < lineIDs.count ? lineIDs[Int(line)] : nextID + (line - UInt64(lineIDs.count))
  }

  private func keepIdentities(from old: String, to new: String) {
    let before = old.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    let after = new.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    guard before.count != after.count else { return }
    if lineIDs.count > before.count { lineIDs.removeLast(lineIDs.count - before.count) }
    while lineIDs.count < before.count {
      lineIDs.append(nextID)
      nextID += 1
    }
    for change in after.difference(from: before) {
      switch change {
      case .remove(let offset, _, _): lineIDs.remove(at: offset)
      case .insert(let offset, _, _):
        lineIDs.insert(nextID, at: offset)
        nextID += 1
      }
    }
  }

  private(set) var pending: String?
  private(set) var failedSave = false
  private var running = false
  private var expected: String?

  private var changes: [(String) -> String?] = []

  func submit(_ next: String, original: String, reapply: ((String) -> String?)? = nil,
    entry: Entry, vault: MobileVault, updated: @escaping (OpenDocument) -> Void, failed: @escaping (Error) -> Void) {
    keepIdentities(from: pending ?? original, to: next)
    pending = next
    if let reapply { changes.append(reapply) }
    guard !running else { return }
    running = true
    failedSave = false
    Task {
      defer { running = false }
      var saved = expected ?? original
      var retried = false
      do {
        while let snapshot = pending {
          let count = changes.count
          do {
            try await Task.detached { [saved] in
              try vault.save(path: entry.path, expected: saved, data: snapshot)
            }.value
          } catch VaultError.Conflict {
            saved = try await Task.detached { try vault.readText(path: entry.path) }.value
            guard !retried, let merged = replay(on: saved) else {
              keepIdentities(from: pending ?? snapshot, to: saved)
              pending = nil
              changes.removeAll()
              expected = nil
              updated(OpenDocument(entry: entry, content: .text(saved), headings: nil))
              failed(VaultError.Conflict)
              return
            }
            keepIdentities(from: pending ?? snapshot, to: merged)
            pending = merged
            retried = true
            continue
          }
          saved = snapshot
          retried = false
          expected = nil
          changes.removeFirst(count)
          if changes.isEmpty { pending = nil }
          updated(OpenDocument(entry: entry, content: .text(snapshot), headings: nil))
        }
      } catch {
        expected = saved
        failedSave = true
        failed(error)
      }
    }
  }

  private func replay(on source: String) -> String? {
    var result = source
    for change in changes {
      guard let next = change(result) else { return nil }
      result = next
    }
    return result
  }
}

private struct IdentifiedTask: Identifiable {
  let row: TaskRow
  let id: UInt64
}

private struct TaskLine: View {
  let row: TaskRow
  let collapsed: Bool
  let toggle: () -> Void
  let edit: () -> Void
  let fold: () -> Void

  var body: some View {
    HStack(alignment: .top, spacing: 0) {
      Button(action: toggle) {
        CheckMark(checked: row.done).frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
      }
      .accessibilityLabel(row.done ? "Reopen Task" : "Complete Task")
      Button(action: edit) {
        HStack(alignment: .top, spacing: Tokens.fib8) {
          if !row.priority.isEmpty { Text(row.priority).textStyle(.uiStrong).foregroundStyle(ink) }
          VStack(alignment: .leading, spacing: Tokens.fib3) {
            Text(row.description).textStyle(.body).strikethrough(row.done)
              .foregroundStyle(row.done ? Colors.textMuted : Colors.text)
            if !row.tags.isEmpty { Text(row.tags).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted) }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          dates
        }
        .multilineTextAlignment(.leading).padding(.vertical, Tokens.fib13)
        .frame(minHeight: Tokens.rowRecent, alignment: .top)
        .contentShape(Rectangle())
      }
      if row.hasChildren {
        Button(action: fold) {
          PixelIcon(collapsed ? .chevronRight : .chevronDown, size: Tokens.iconSm)
            .frame(width: Tokens.rowIos, height: Tokens.rowIos)
        }.accessibilityLabel(collapsed ? "Show Subtasks" : "Hide Subtasks")
      }
    }
    .buttonStyle(TouchStyle())
    .overlay(alignment: .top) { Colors.hairline.frame(height: Tokens.borderWidth) }
    .animation(UIAccessibility.isReduceMotionEnabled ? nil : Feedback.quick, value: row.done)
    .padding(.leading, CGFloat(min(4, row.depth)) * Tokens.fib21)
  }

  private var dates: some View {
    VStack(alignment: .trailing, spacing: Tokens.fib3) {
      if !row.due.isEmpty {
        Text(TaskDate.short(row.due)).textStyle(.uiSecondary)
          .foregroundStyle(!row.done && row.due < TaskDate.today ? Colors.danger : Colors.text)
      }
      if !row.date.isEmpty {
        Text("created \(TaskDate.short(row.date))").textStyle(.caption).foregroundStyle(Colors.textMuted)
      }
    }.fixedSize(horizontal: true, vertical: false)
  }

  private var ink: Color {
    switch row.priority {
    case "A": Colors.prioAInk
    case "B": Colors.prioBInk
    case "C": Colors.prioCInk
    case "D": Colors.prioDInk
    case "E": Colors.prioEInk
    default: Colors.prioNone
    }
  }
}
