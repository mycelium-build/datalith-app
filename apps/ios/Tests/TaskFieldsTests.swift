import Testing

@testable import DatalithDuo

@Test func changingTaskDeadlineKeepsOtherDatesAndLines() throws {
  let first = "(B) 2026-03-12 Sow basil +garden due:2026-05-01 rec:1y"
  let next = "\r\n  2026-03-12 Find seeds\r\n"
  let source = first + next
  let row = try #require(tasks(source: source, filter: .all, priority: "", sort: .fileOrder,
    reverse: false, query: "").rows.first)
  var fields = TaskFields(row: row, source: source)
  fields.due = "2026-05-05"
  #expect(fields.apply(to: source) == first.replacingOccurrences(of: "05-01", with: "05-05") + next)
}
