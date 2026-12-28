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
  private(set) var row: TaskRow
  private var original: String
  var text: String
  var priority: String
  var due: String

  init(row: TaskRow, source: String) {
    self.row = row
    original = source
    text = taskDescription(source: source, line: row.line) ?? row.description
    priority = row.priority
    due = row.due
  }

  var changed: Bool {
    text != taskDescription(source: original, line: row.line) || priority != row.priority || due != row.due
  }

  mutating func accept(_ source: String, line: UInt64) {
    original = source
    row.line = line
    row.priority = priority
    row.due = due
  }

  func line(in source: String) -> UInt64? {
    if original.utf8.elementsEqual(source.utf8) { return row.line }
    let before = original.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    let target = before[Int(row.line)]
    guard before.count(where: { $0.utf8.elementsEqual(target.utf8) }) == 1 else { return nil }
    let after = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    let matches = after.indices.filter { after[$0].utf8.elementsEqual(target.utf8) }
    return matches.count == 1 ? UInt64(matches[0]) : nil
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
    guard let line = line(in: source),
      var result = setTaskDescription(source: source, line: line, description: text) else { return nil }
    if priority != row.priority {
      guard let changed = setTaskPriority(source: result, line: line, priority: priority) else { return nil }
      result = changed
    }
    guard due != row.due else { return result }
    return setTaskDue(source: result, line: line, due: due)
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
