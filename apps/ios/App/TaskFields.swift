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
    case all = "All", overdue = "Overdue", today = "Today", week = "Next 7 Days"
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
    priority = row.priority
    due = row.due
    let parts = Self.parts(row, in: source)
    text = parts.title
    project = parts.project
    context = parts.context
  }

  private static func parts(_ row: TaskRow, in source: String)
    -> (title: String, project: String, context: String, metadata: [String]) {
    let raw = taskDescription(source: source, line: row.line) ?? row.description
    var project = "", context = ""
    var metadata: [String] = []
    let title = raw.split(whereSeparator: \.isWhitespace).filter { word in
      if word.count > 1, word.first == "+", project.isEmpty { project = String(word); return false }
      if word.count > 1, word.first == "@", context.isEmpty { context = String(word); return false }
      if word.wholeMatch(of: /[a-zA-Z][\w-]*:[^\/\s]\S*/) != nil { metadata.append(String(word)); return false }
      return true
    }
    return (title.joined(separator: " "), project, context, metadata)
  }

  var editing: Bool { target != nil && target?.parent == nil }
  var title: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

  private var letter: String? { title.prefixMatch(of: /^\([A-Z]\)\s/).map { String($0.output) } }

  private var description: String {
    let name = String(title.dropFirst(letter?.count ?? 0))
    let words = name.split(whereSeparator: \.isWhitespace)
    return [name, words.contains(where: { $0.hasPrefix("+") }) ? "" : project,
      words.contains(where: { $0.hasPrefix("@") }) ? "" : context,
      due.isEmpty || words.contains(where: { $0.hasPrefix("due:") }) ? "" : "due:" + due]
      .filter { !$0.isEmpty }.joined(separator: " ")
  }

  var input: String? {
    guard !title.isEmpty else { return nil }
    let label = letter.map { String($0.dropLast()) } ?? (priority.isEmpty ? "" : "(\(priority))")
    return [label, TaskDate.today, description].filter { !$0.isEmpty }.joined(separator: " ")
  }

  func editedFields() -> TaskFields? {
    guard let target, var fields = target.fields() else { return nil }
    let parts = Self.parts(fields.row, in: target.original)
    if title != parts.title || project != parts.project || context != parts.context {
      fields.text = ([title.isEmpty ? parts.title : title, project, context] + parts.metadata).filter { !$0.isEmpty }.joined(separator: " ")
    }
    fields.priority = priority
    fields.due = due
    return fields
  }

  func addingChild(to source: String, today: String) -> String? {
    guard let line = target?.fields()?.line(in: source),
      let last = deleteTask(source: source, line: line)?.removed.last,
      let next = addSubtask(source: source, line: line, today: today, description: description)
    else { return nil }
    // The core supplies the sibling indentation and inserts immediately after the parent.
    var result = next
    if line < last {
      let breaks = next.indices.filter { next[$0].isNewline }
      let start = next.index(after: breaks[Int(line)])
      let end = next.index(after: breaks[Int(line + 1)])
      let child = next[start..<end]
      if breaks.count > Int(last + 1) {
        result.insert(contentsOf: child, at: next.index(after: breaks[Int(last + 1)]))
      } else {
        result += child.suffix(1) + child.dropLast()
      }
      result.removeSubrange(start..<end)
    }
    let value = letter.map { String($0.dropFirst().prefix(1)) } ?? priority
    if value.isEmpty { return result }
    return setTaskPriority(source: result, line: last + 1, priority: value)
  }
}
