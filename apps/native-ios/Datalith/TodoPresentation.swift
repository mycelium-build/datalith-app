import SwiftUI

extension TodoFilter {
  static let choices: [Self] = [.all, .incomplete, .completed, .priorityA, .priorityB, .priorityC]
  var label: String {
    switch self {
    case .all: "All"
    case .incomplete: "Incomplete"
    case .completed: "Completed"
    case .priorityA: "Priority A"
    case .priorityB: "Priority B"
    case .priorityC: "Priority C"
    }
  }
}

extension TodoSort {
  static let choices: [Self] = [.priority, .date, .description, .project, .context]
  var label: String {
    switch self {
    case .priority: "Priority"
    case .date: "Date"
    case .description: "Description"
    case .project: "Project"
    case .context: "Context"
    }
  }
}

@Observable @MainActor
final class TodoDraft {
  let original: TodoRow
  let source: String
  var description: String
  var priority: String?
  var date: String?

  init(_ row: TodoRow, source: String) {
    original = row
    self.source = source
    description = row.description
    priority = row.priority
    date = row.date
  }
  var changed: Bool {
    description != original.description || priority != original.priority || date != original.date
  }
}

@Observable @MainActor
final class TodoPresentation {
  enum Sheet: String, Identifiable {
    case task, filters
    var id: Self { self }
  }
  static let defaults = TodoQuery(
    filter: .all, sort: .date, descending: false, search: "", tags: [], collapsed: [])
  var query = defaults
  var active: Bool {
    query.filter != .all || query.sort != .date || query.descending || !query.search.isEmpty
      || !query.tags.isEmpty
  }
  var sheet: Sheet?
  var draft: TodoDraft?
  var focusSearch = false
  var focusDescription = false
  var focusAdd = 0
  var addFocused = false
  private let key: String

  init(key: String = "") {
    self.key = "todo.collapsed/" + key
    query.collapsed = (UserDefaults.standard.array(forKey: self.key) as? [NSNumber] ?? []).map(
      \.uint64Value)
  }
  func collapse(_ lines: [UInt64]) {
    query.collapsed = lines
    UserDefaults.standard.set(lines, forKey: key)
  }
  func toggle(_ line: UInt64) {
    collapse(
      query.collapsed.contains(line)
        ? query.collapsed.filter { $0 != line } : query.collapsed + [line])
  }
  func reset() {
    let saved = query.collapsed
    query = Self.defaults
    query.collapsed = saved
  }
  func showFilters(search: Bool) {
    focusSearch = search
    sheet = .filters
  }
  func open(_ row: TodoRow, source: String, focus: Bool = false) {
    draft = TodoDraft(row, source: source)
    focusDescription = focus
    sheet = .task
  }
  @discardableResult
  func apply(_ edit: TodoEdit, to model: AppModel) -> TodoChange? {
    guard model.todo === self, model.documentKind == .todo, model.todoWritable, !model.loading
    else { return nil }
    do {
      let change = try changeTodo(source: model.source, edit: edit)
      guard change.source != model.source else { return change }
      model.edited(change.source)
      Task { await model.flush() }
      return change
    } catch {
      model.showToast(fileMessage(error))
      return nil
    }
  }
  @discardableResult
  func save(_ model: AppModel) -> Bool {
    guard let draft, draft.changed else { return true }
    guard model.source == draft.source else {
      model.showToast("Task changed on disk")
      return false
    }
    return apply(
      .edit(
        line: draft.original.line,
        description: draft.description.components(separatedBy: .newlines).filter { !$0.isEmpty }
          .joined(separator: " "),
        priority: draft.priority, date: draft.date), to: model) != nil
  }
  func addSubtask(_ model: AppModel) {
    guard let draft, draft.source == model.source, save(model),
      let change = apply(.subtask(line: draft.original.line), to: model)
    else { return }
    collapse(
      query.collapsed.filter { $0 != draft.original.line }.map { $0 >= change.line ? $0 + 1 : $0 })
    if let child = todoPage(source: change.source, query: Self.defaults).rows.first(where: {
      $0.line == change.line
    }) {
      open(child, source: change.source, focus: true)
    }
  }
  func delete(_ model: AppModel) {
    guard let draft, draft.source == model.source,
      let change = apply(.delete(line: draft.original.line), to: model),
      let removed = change.deleted
    else { return }
    self.draft = nil
    sheet = nil
    let previous = query.collapsed
    let count =
      UInt64(removed.text.utf8.filter { $0 == 10 }.count) + (removed.text.utf8.last == 10 ? 0 : 1)
    collapse(
      previous.compactMap { line in
        if line < removed.line { return line }
        return line >= removed.line + count ? line - count : nil
      })
    // The Undo restores into the vault the task was deleted in, never another one.
    let session = model.bound
    model.showToast("Task deleted") { [weak self, weak model] in
      guard let self, let model, model.bound == session else { return }
      guard model.todo === self, model.source == change.source else {
        model.showToast("Task list has changed")
        return
      }
      if self.apply(.restore(deleted: removed), to: model) != nil { self.collapse(previous) }
    }
  }
}

func priorityColor(_ letter: String) -> Color {
  // Same fixed badge palette as datalith-ui/src/editors/todo_txt.
  let rgb: Int =
    switch letter {
    case "A": 0xEF4444
    case "B": 0xF97316
    case "C": 0xEAB308
    case "D": 0x22C55E
    case "E": 0x3B82F6
    default: 0x9CA3AF
    }
  return Color(
    red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
    blue: Double(rgb & 255) / 255)
}
