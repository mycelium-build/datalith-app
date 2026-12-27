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
  var text: String
  var priority: String
  var due: String

  init(row: TaskRow, source: String) {
    self.row = row
    text = taskDescription(source: source, line: row.line) ?? row.description
    priority = row.priority
    due = row.due
  }

  func apply(to source: String) -> String? {
    guard var result = setTaskDescription(source: source, line: row.line, description: text) else { return nil }
    if priority != row.priority {
      guard let changed = setTaskPriority(source: result, line: row.line, priority: priority) else { return nil }
      result = changed
    }
    guard due != row.due else { return result }
    return setTaskDue(source: result, line: row.line, due: due)
  }
}

struct TaskFilters {
  var status = TextKey.all
  var priority = ""
  var project = ""
  var context = ""
  var deadline = Deadline.all
  var sort = TextKey.fileOrder
  var reverse = false

  enum Deadline: String, CaseIterable {
    case all = "All", overdue = "Overdue", today = "Today", week = "Next 7 days", month = "This Month", none = "No due date"

    func includes(_ value: String) -> Bool {
      switch self {
      case .all: true
      case .none: value.isEmpty
      case .month: value.prefix(7) == TaskDate.today.prefix(7)
      case .today: value == TaskDate.today
      case .overdue: !value.isEmpty && value < TaskDate.today
      case .week: value >= TaskDate.today && value < TaskDate.stamp(Calendar.current.date(byAdding: .day, value: 7, to: .now) ?? .now)
      }
    }
  }

  var active: Bool {
    status != .all || !priority.isEmpty || !project.isEmpty || !context.isEmpty || deadline != .all
  }

  func list(_ source: String, collapsed: Set<UInt64>, query: String, doneLast: Bool) -> TaskList {
    var page = tasksCollapsed(source: source, filter: status, priority: "", sort: sort,
      reverse: reverse, query: query, collapsed: query.isEmpty ? Array(collapsed) : [])
    var groups: [[TaskRow]] = []
    for row in page.rows {
      if row.depth == 0 || groups.isEmpty { groups.append([]) }
      let tags = row.tags.split(separator: " ")
      guard priority.isEmpty || row.priority == priority,
        project.isEmpty || tags.contains(Substring(project)),
        context.isEmpty || tags.contains(Substring(context)),
        deadline == .all || deadline.includes(row.due) else { continue }
      groups[groups.count - 1].append(row)
    }
    if doneLast { groups.sort { $0.first?.done != true && $1.first?.done == true } }
    page.rows = groups.flatMap { $0 }
    return page
  }
}
