import Foundation

enum TaskDate {
  private static let format = Date.ISO8601FormatStyle(timeZone: .current).year().month().day()
  static func stamp(_ value: Date) -> String { value.formatted(format) }
  static var today: String { stamp(.now) }
  static func parse(_ value: String) -> Date? { try? format.parse(value) }

  static func short(_ value: String) -> String {
    guard let date = parse(value) else { return value }
    if Calendar.current.isDateInToday(date) { return "Today" }
    if Calendar.current.isDateInTomorrow(date) { return "Tomorrow" }
    return date.formatted(.dateTime.day().month(.abbreviated))
  }
}

struct TaskFields {
  let row: TaskRow
  private let original: String
  var input: TaskInput
  var text: String {
    get { input.title }
    set { input.title = newValue }
  }
  var priority: String {
    get { input.priority }
    set { input.priority = newValue }
  }
  var due: String {
    get { input.due }
    set { input.due = newValue }
  }

  init(row: TaskRow, source: String) {
    self.row = row
    original = source
    input = taskInput(source: source, line: row.line)
      ?? TaskInput(title: row.description, priority: row.priority, due: row.due, project: "", context: "")
  }

  func line(in source: String) -> UInt64? {
    unchangedTaskLine(original: original, line: row.line, source: source)
  }

  func deletion(in source: String) -> TaskDeletion? {
    guard let line = line(in: source), let change = deleteTask(source: source, line: line) else { return nil }
    if !original.utf8.elementsEqual(source.utf8) {
      guard let previous = deleteTask(source: original, line: row.line) else { return nil }
      let before = original.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
      let after = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
      guard previous.removed.count == change.removed.count,
        zip(previous.removed, change.removed).allSatisfy({ before[Int($0)].utf8.elementsEqual(after[Int($1)].utf8) })
      else { return nil }
    }
    return change
  }

  func apply(to source: String) -> String? {
    guard let line = line(in: source) else { return nil }
    return applyTaskInput(source: source, line: line, input: input)
  }
}

struct TaskFilters: Equatable {
  var status = TextKey.all
  var priority = ""
  var project = ""
  var context = ""
  var deadline = Deadline.all
  var sort = TextKey.fileOrder
  var reverse = false

  enum Deadline: String, CaseIterable {
    case all = "All", overdue = "Overdue", today = "Today", week = "Next 7 Days"
    case month = "This Month", later = "After This Month", none = "No Due Date"

    var preset: TaskDeadline {
      switch self {
      case .all: .all
      case .overdue: .overdue
      case .today: .today
      case .week: .week
      case .month: .month
      case .later: .later
      case .none: .undated
      }
    }
  }

  func list(_ source: String, collapsed: Set<UInt64>, query: String, doneLast: Bool) -> TaskList {
    let options = taskViewOptions(project: project, context: context, deadline: deadline.preset,
      today: TaskDate.today, doneLast: doneLast)
    return tasksCollapsed(source: source, filter: status, priority: priority, sort: sort,
      reverse: reverse, query: query, collapsed: query.isEmpty ? Array(collapsed) : [], options: options)
  }
}

struct NewTask: Codable, Equatable {
  var text = ""
  var priority = ""
  var due = ""
  var project = ""
  var context = ""
  var target: Target?

  struct Target: Codable, Equatable {
    let line: UInt64
    let original: String
    var parent: String?

    func fields() -> TaskFields? {
      let list = tasks(source: original, filter: .all, priority: "", sort: .fileOrder, reverse: false, query: "")
      guard let row = list.rows.first(where: { $0.line == line }) else { return nil }
      return TaskFields(row: row, source: original)
    }
  }

  init() {}

  init(editing row: TaskRow, source: String) {
    target = Target(line: row.line, original: source)
    let parts = TaskFields(row: row, source: source).input
    priority = parts.priority
    due = parts.due
    text = parts.title
    project = parts.project
    context = parts.context
  }

  var editing: Bool { target != nil && target?.parent == nil }
  var title: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

  private var fields: TaskInput {
    TaskInput(title: text, priority: priority, due: due, project: project, context: context)
  }

  var input: String? { composeTask(input: fields, today: TaskDate.today) }

  func editedFields() -> TaskFields? {
    guard var result = target?.fields() else { return nil }
    result.input = fields
    return result
  }

  func childInsertion(in source: String, today: String) -> TaskInsertion? {
    guard let line = target?.fields()?.line(in: source) else { return nil }
    return appendSubtask(source: source, line: line, today: today, input: fields)
  }

  func addingChild(to source: String, today: String) -> String? {
    childInsertion(in: source, today: today)?.source
  }
}
