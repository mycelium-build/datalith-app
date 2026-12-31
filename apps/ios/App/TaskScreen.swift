import SwiftUI

struct TaskScreen: View {
  let entry: Entry
  let source: String
  let folder: OpenFolder
  let layout: PanelLayout
  let toolbar: NoteToolbar?
  let top: CGFloat
  let hideBars: (Bool) -> Void
  let updated: (OpenDocument) -> Void
  private var doneLast: Bool { Preferences.shared.flag("doneLast") }
  @Environment(\.passage) private var passage
  @State private var lit: UInt64?
  @State private var scroll = TaskScroll()
  @Namespace private var viewport
  let filters: TaskFilters
  let setFilters: (TaskFilters) -> Void
  @State private var filtering = false
  @State private var collapsed: Set<UInt64> = []
  @State private var draft: NewTask?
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
    .coordinateSpace(name: viewport)
    .onAppear {
      if !folder.readOnly { draft = storedDraft.read() }
    }
    .onChange(of: draft) { _, value in
      if let value { storedDraft.save(value) }
    }
    .onChange(of: source) { old, new in writes.refresh(from: old, to: new) }
    .onChange(of: draft?.target?.line) { _, _ in revealEditor() }
    .modifier(TaskPosition(scroll: scroll))
    .onChange(of: filters) { scroll.didFilter(list.rows, writes: writes) }
    .task(id: inserted) { await showNewTask() }
    .onScrollGeometryChange(for: CGFloat.self) { $0.contentInsets.bottom } action: { _, _ in
      revealEditor()
    }
    .onScrollGeometryChange(for: CGSize.self) { $0.containerSize } action: { _, _ in
      revealEditor()
    }
    .task(id: passage) {
      if let passage { await reveal(passage) }
    }
    .contentMargins(.top, top, for: .scrollContent)
    .modifier(DocumentScroll(phone: layout.phone, searchTop: !finding ? top : nil, hideBars: hideBars) { finding = true })
    .safeAreaBar(edge: .bottom, spacing: 0) { bottom }
    .documentTools(layout, toolbar, count: folder.readOnly ? 1 : 2) { tools(list) }
    .preference(key: FileEditorBusy.self, value: filtering || writes.pending != nil)
    .preference(key: TaskComposerPresented.self, value: draft != nil)
    .onChange(of: failure) { if failure != nil { Feedback.reject() } }
    .alert("Couldn’t Save Task", isPresented: errorAlert) { retry } message: {
      Text(failure ?? "")
    }
  }

  private func rows(_ list: TaskList) -> some View {
    let target = draftLine
    return VStack(alignment: .leading, spacing: 0) {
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
          TaskLine(row: target == row.line ? preview(row) : row, collapsed: collapsed.contains(row.line),
            toggle: { toggle(row) },
            edit: { draft = NewTask(editing: row, source: current) },
            fold: { if !collapsed.insert(row.line).inserted { collapsed.remove(row.line) } })
            .disabled(folder.readOnly || draft != nil)
            .background {
              if filtering { scroll.track(task.id, in: viewport, top: top) }
              if target == row.line {
                Colors.selection.overlay(alignment: .leading) { Colors.accent.frame(width: Tokens.fib3) }
              } else if glowing && inserted == task.id {
                Colors.accent.opacity(0.25)
              }
            }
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
    .frame(maxWidth: Tokens.measure + 2 * Tokens.marginIos)
  }

  private var draftLine: UInt64? {
    guard let target = draft?.target else { return nil }
    if target.original == current { return target.line }
    return target.fields()?.line(in: current)
  }

  private func preview(_ row: TaskRow) -> TaskRow {
    guard let draft, draft.editing else { return row }
    var preview = row
    preview.description = draft.title
    preview.priority = draft.priority
    preview.due = draft.due
    preview.tags = [draft.project, draft.context].filter { !$0.isEmpty }.joined(separator: " ")
    return preview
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
    scroll.reveal(target.map { writes.id(for: $0) }, anchor: UnitPoint(x: 0.5, y: 0.35))
    try? await Task.sleep(for: .milliseconds(563))
    if !Task.isCancelled { lit = nil }
  }

  @ViewBuilder private var retry: some View {
    if writes.failedSave {
      Button("Try Again") { if let pending = writes.pending { persist(pending) } }
      Button("Keep Editing", role: .cancel) {}
    } else if let unsaved = writes.unsaved {
      Button("Copy My List") { UIPasteboard.general.string = unsaved; writes.clearUnsaved() }
      Button("Discard My Changes", role: .destructive) { writes.clearUnsaved() }
    }
  }

  private var errorAlert: Binding<Bool> {
    Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
  }

  @ViewBuilder private func tools(_ list: TaskList) -> some View {
    Button { scroll.beginFiltering(); filtering = true } label: {
      FilterLabel(title: "Filter Tasks", active: filters != TaskFilters())
    }
    .popover(isPresented: $filtering) {
      let popover = layout.tablet || layout.split
      let height: CGFloat = 420
      FilterTasks(filters: Binding(get: { filters }, set: { next in
        guard next != filters else { return }
        scroll.willFilter(list.rows, writes: writes, reset: next == TaskFilters())
        setFilters(next)
      }), tags: tags)
        .frame(idealHeight: height, maxHeight: popover ? height : nil)
        .presentationCompactAdaptation(popover ? .popover : .sheet)
        .presentationDetents([.height(height)])
        .presentationDragIndicator(popover ? .automatic : .visible)
        .onChange(of: filters) { Feedback.select() }
    }
    .accessibilityLabel("Filter Tasks")
    if !folder.readOnly {
      Button {
        if draft == nil { draft = NewTask() }
        else if draft?.input != nil || draft?.editing == true { submit(more: false) }
        else { finish() }
      } label: { Label { Text("Add a Task") } icon: { PixelIcon(.todoPlus) } }
        .accessibilityLabel("Add a Task")
    }
  }

  @ViewBuilder private var bottom: some View {
    if let draft {
      // The glass can outlive its editor while the bar is being dismissed.
      let value = Binding(get: { self.draft ?? draft }, set: { if self.draft != nil { self.draft = $0 } })
      TaskComposer(calendarBottom: layout.phone ? layout.insets.bottom : 0, tags: tags, draft: value,
        save: submit, cancel: finish, subtask: startChild, remove: remove)
        .padding(.bottom, layout.inputBottom)
        .frame(maxWidth: layout.fullHeight < 500 ? .infinity : 540)
    } else if !deleted.isEmpty {
      VStack(spacing: Tokens.fib5) {
        ForEach(deleted) { item in
          FileMessage(message: "Deleted “\(item.title)”", dismiss: { dismiss(item) }, undo: { restore(item) },
            created: item.created)
        }
      }
      .padding(.bottom, layout.insets.bottom + Tokens.fib13)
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
    if more { draft = NewTask() } else { finish() }
  }

  private func revealEditor() {
    if glowing, let inserted { scroll.reveal(inserted) }
    else if let line = draftLine { scroll.reveal(writes.id(for: line)) }
  }

  private func showNewTask() async {
    guard let inserted else { return }
    glowing = true
    await Task.yield()
    guard !Task.isCancelled else { return }
    withAnimation(reduceMotion ? nil : .snappy) { scroll.reveal(inserted) }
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

  private func finish() {
    draft = nil
    if writes.pending == nil { storedDraft.clear() }
  }

  private func submit(more: Bool) {
    guard let draft else { return }
    if draft.editing {
      guard commitEdit() != nil else { return }
      finish()
    } else if let target = draft.target {
      let today = TaskDate.today
      guard let change = draft.childInsertion(in: current, today: today),
        let line = target.fields()?.line(in: current) else { taskChanged(); return }
      let next = change.source
      persist(next) { draft.addingChild(to: $0, today: today) }
      if more {
        var child = NewTask()
        child.target = .init(line: line, original: next, parent: target.parent)
        self.draft = child
      } else { finish() }
      inserted = writes.id(for: change.line)
    } else if let input = draft.input {
      add(input, more: more)
    }
  }

  private func commitEdit() -> (String, UInt64)? {
    guard let fields = draft?.editedFields(), let line = fields.line(in: current),
      let next = fields.apply(to: current) else { taskChanged(); return nil }
    if next != current { persist(next, reapply: fields.apply) }
    return (next, line)
  }

  private func startChild() {
    guard let (next, line) = commitEdit(), let draft else { return }
    var child = NewTask()
    child.target = .init(line: line, original: next, parent: draft.title)
    collapsed.remove(line)
    self.draft = child
  }

  private func remove() {
    guard let fields = draft?.target?.fields(), let change = fields.deletion(in: current) else {
      taskChanged()
      return
    }
    if deleted.count == 3 { deleted.removeFirst() }
    deleted.append(Removed(title: fields.row.description, change: change))
    finish()
    persist(change.source) { fields.deletion(in: $0)?.source }
  }

  private func taskChanged() {
    failure = "The task changed or couldn’t be found. The list has been reloaded."
  }

  private func persist(_ next: String, reapply: ((String) -> String?)? = nil) {
    guard !folder.readOnly else { return }
    if current.count(where: \.isNewline) != next.count(where: \.isNewline) { collapsed.removeAll() }
    writes.submit(next, original: source, reapply: reapply, entry: entry, vault: folder.vault, updated: updated,
      saved: { if draft == nil { storedDraft.clear() } }) { error in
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

  private var tracked: String?

  func refresh(from old: String, to new: String) {
    if pending == nil && tracked != new { keepIdentities(from: old, to: new) }
  }

  private func keepIdentities(from old: String, to new: String) {
    tracked = new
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
  private(set) var unsaved: String?
  func clearUnsaved() { unsaved = nil }
  private var running = false
  private var queue = MobileTaskWrites()

  func submit(_ next: String, original: String, reapply: ((String) -> String?)? = nil,
    entry: Entry, vault: MobileVault, updated: @escaping (OpenDocument) -> Void,
    saved onSave: @escaping () -> Void = {}, failed: @escaping (Error) -> Void) {
    if let reapply {
      queue.submit(original: original, after: next, edit: TaskEdit(reapply))
      keepIdentities(from: pending ?? original, to: next)
      pending = next
    }
    guard !running else { return }
    running = true
    failedSave = false
    Task {
      defer { running = false }
      do {
        while let batch = queue.batch() {
          let (saved, conflict) = try await save(batch, path: entry.path, vault: vault)
          if !conflict && queue.isEmpty() { pending = nil; onSave() }
          updated(OpenDocument(entry: entry, content: .text(saved), headings: nil))
          if conflict { failed(VaultError.Conflict); return }
        }
      } catch {
        failedSave = true
        failed(error)
      }
    }
  }

  private func save(_ first: TaskWriteBatch, path: String, vault: MobileVault) async throws -> (String, Bool) {
    var batch = first
    var retried = false
    while true {
      do {
        try await Task.detached { [batch] in
          try vault.save(path: path, expected: batch.expected, data: batch.data)
        }.value
        queue.confirm(count: batch.count)
        return (batch.data, false)
      } catch VaultError.Conflict {
        let latest = try await Task.detached { try vault.readText(path: path) }.value
        switch queue.reconcile(latest: latest) {
        case .saved:
          return (latest, false)
        case .conflict:
          keepIdentities(from: pending ?? batch.data, to: latest)
          unsaved = pending
          pending = nil
          queue = MobileTaskWrites()
          return (latest, true)
        case .retry:
          guard let merged = queue.batch() else { throw VaultError.Conflict }
          keepIdentities(from: pending ?? batch.data, to: merged.data)
          pending = merged.data
          guard !retried else { throw VaultError.Conflict }
          retried = true
          batch = merged
        }
      }
    }
  }
}

// Reconciliation calls the edit synchronously on the queue owner's actor.
private final class TaskEdit: TaskReapply, @unchecked Sendable {
  private let edit: (String) -> String?
  init(_ edit: @escaping (String) -> String?) { self.edit = edit }
  func apply(source: String) -> String? { edit(source) }
}

private struct IdentifiedTask: Identifiable {
  let row: TaskRow
  let id: UInt64
}
