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

struct TaskFilters: Equatable {
  var status = TextKey.all
  var priority = ""
  var project = ""
  var context = ""
  var deadline = Deadline.all
  var sort = TextKey.fileOrder
  var reverse = false

  enum Deadline: String, CaseIterable {
    case all = "All", overdue = "Overdue", today = "Today", week = "Next 7 days"
    case month = "This Month", later = "After This Month", none = "No Due Date"

    var bounds: (from: String, before: String) {
      let now = Date.now
      let calendar = Calendar.current
      let start = TaskDate.stamp(now)
      let month = calendar.dateInterval(of: .month, for: now)
      switch self {
      case .all, .none: return ("", "")
      case .overdue: return ("", start)
      case .today, .week:
        let end = calendar.date(byAdding: .day, value: self == .today ? 1 : 7, to: now)
        return (start, TaskDate.stamp(end ?? now))
      case .month: return (TaskDate.stamp(month?.start ?? now), TaskDate.stamp(month?.end ?? now))
      case .later: return (TaskDate.stamp(month?.end ?? now), "")
      }
    }
  }

  var active: Bool {
    status != .all || !priority.isEmpty || !project.isEmpty || !context.isEmpty || deadline != .all
  }

  func list(_ source: String, collapsed: Set<UInt64>, query: String, doneLast: Bool) -> TaskList {
    let range = deadline.bounds
    let options = TaskViewOptions(project: project, context: context, dueFrom: range.from,
      dueBefore: range.before, undated: deadline == .none, doneLast: doneLast)
    return tasksCollapsed(source: source, filter: status, priority: priority, sort: sort,
      reverse: reverse, query: query, collapsed: query.isEmpty ? Array(collapsed) : [], options: options)
  }
}
