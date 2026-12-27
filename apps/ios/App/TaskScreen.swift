import SwiftUI

struct TaskScreen: View {
  let entry: Entry
  let source: String
  let folder: OpenFolder
  let layout: PanelLayout
  let top: CGFloat
  let hideBars: (Bool) -> Void
  let updated: (OpenDocument) -> Void
  @AppStorage("tasksDoneLast") private var doneLast = false
  @State private var filters = TaskFilters()
  @State private var collapsed: Set<UInt64> = []
  @State private var editing: TaskRow?
  @State private var adding = false
  @State private var saving = false
  @State private var deleted: TaskDeletion?
  @State private var failure: String?
  @State private var finding = false
  @State private var query = ""

  private var tags: [String] {
    Array(Set(source.split(whereSeparator: \.isWhitespace).filter {
      $0.hasPrefix("+") || $0.hasPrefix("@")
    }.map(String.init))).sorted()
  }

  var body: some View {
    let list = filters.list(source, collapsed: collapsed, query: query, doneLast: doneLast)
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        if finding {
          FindInView(query: $query) { finding = false }.padding(.bottom, Tokens.fib13)
        }
        FileTitle(entry: entry).padding(.bottom, Tokens.fib13)
        header(list)
        ForEach(list.rows, id: \.line) { row in
          TaskLine(row: row, collapsed: collapsed.contains(row.line),
            toggle: { persist(toggleTask(source: source, line: row.line, today: TaskDate.today)) },
            edit: { editing = row },
            fold: { if !collapsed.insert(row.line).inserted { collapsed.remove(row.line) } })
            .disabled(folder.readOnly || saving || adding)
        }
      }
      .padding(.horizontal, Tokens.marginIos)
      .padding(.bottom, layout.insets.bottom + Tokens.fib13)
      .frame(maxWidth: Tokens.measure)
    }
    .contentMargins(.top, top, for: .scrollContent)
    .modifier(DocumentScroll(phone: layout.phone, hideBars: hideBars) { finding = true })
    .safeAreaInset(edge: .bottom) { bottom }
    .toolbar { tools }
    .sheet(isPresented: Binding(get: { editing != nil }, set: { if !$0 { editing = nil } })) {
      if let row = editing {
        TaskEditSheet(fields: TaskFields(row: row, source: source), save: edit) {
          if let change = deleteTask(source: source, line: row.line) {
            persist(change.source, deletion: change)
          }
        }
        .disabled(saving)
        .alert("Task Could Not Be Saved", isPresented: errorAlert) {} message: { Text(failure ?? "") }
      }
    }
    .alert("Task Could Not Be Saved", isPresented: editing == nil ? errorAlert : .constant(false)) {} message: {
      Text(failure ?? "")
    }
  }

  private var errorAlert: Binding<Bool> {
    Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
  }

  private var tools: some ToolbarContent {
    ToolbarItemGroup(placement: layout.column ? .topBarLeading : .topBarTrailing) {
      Menu {
        FilterTasks(filters: $filters, tags: tags)
      } label: {
        PixelIcon(.funnel).overlay(alignment: .topTrailing) {
          if filters.active || filters.sort != .fileOrder || filters.reverse {
            Circle().fill(Colors.accent).frame(width: 8, height: 8).offset(x: 4, y: -3)
          }
        }
      }
      .accessibilityLabel("Filter Tasks")
      if !folder.readOnly {
        Button { adding.toggle() } label: { PixelIcon(.todoPlus) }
          .accessibilityLabel("Add a Task")
      }
    }
  }

  @ViewBuilder private var bottom: some View {
    if adding {
      NewTaskForm(tags: tags, save: { persist(addTask(source: source, input: $0)) }, cancel: { adding = false })
        .disabled(saving)
        .background(.regularMaterial)
        .padding(.bottom, layout.insets.bottom)
        .frame(maxWidth: Tokens.measure)
    } else if let deleted, deleted.source == source {
      HStack {
        Text("Task deleted")
        Button("Undo") { persist(undoTaskDeletion(source: source, deletion: deleted)) }.tint(Colors.accent)
        Button { self.deleted = nil } label: { PixelIcon(.close, size: Tokens.iconSm) }.accessibilityLabel("Dismiss")
      }
      .padding(Tokens.fib13).glassEffect().padding(.bottom, layout.insets.bottom + Tokens.fib8)
    }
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
          chip(filters.status == .completed ? "Done" : "To Do") { filters.status = .all }
        }
        if !filters.priority.isEmpty { chip("Priority " + filters.priority) { filters.priority = "" } }
        if !filters.project.isEmpty { chip(filters.project) { filters.project = "" } }
        if !filters.context.isEmpty { chip(filters.context) { filters.context = "" } }
        if filters.deadline != .all { chip(filters.deadline.rawValue) { filters.deadline = .all } }
      }.frame(minHeight: Tokens.rowIos)
    }.scrollIndicators(.hidden)
  }

  private func chip(_ title: String, remove: @escaping () -> Void) -> some View {
    Button(action: remove) {
      HStack {
        Text(title).textStyle(.uiSecondary)
        PixelIcon(.close, size: Tokens.iconSm)
      }
      .padding(Tokens.fib8)
      .foregroundStyle(Colors.textSelected)
      .background(Colors.tintSoft, in: Capsule())
    }
  }

  private func edit(_ fields: TaskFields, child: String) {
    var next = fields.apply(to: source)
    if !child.isEmpty, let changed = next {
      next = addSubtask(source: changed, line: fields.row.line, today: TaskDate.today, description: child)
    }
    persist(next)
  }

  private func persist(_ next: String?, deletion: TaskDeletion? = nil) {
    guard !saving, !folder.readOnly else { return }
    guard let next else { failure = "Check the task text and date."; return }
    saving = true
    Task {
      defer { saving = false }
      do {
        try await Task.detached { [vault = folder.vault, entry, source] in
          try vault.save(path: entry.path, expected: source, data: next)
        }.value
        if source.count(where: \.isNewline) != next.count(where: \.isNewline) { collapsed.removeAll() }
        deleted = deletion
        adding = false
        editing = nil
        updated(OpenDocument(entry: entry, content: .text(next), headings: nil))
      } catch {
        failure = (error as? VaultError)?.message ?? error.localizedDescription
      }
    }
  }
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
            Text(row.title).textStyle(.body).strikethrough(row.done)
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
    .buttonStyle(.plain)
    .overlay(alignment: .top) { Colors.hairline.frame(height: Tokens.borderWidth) }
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
