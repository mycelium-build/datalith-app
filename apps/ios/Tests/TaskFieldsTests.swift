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

@MainActor @Test func editsFollowOnlyAnUnchangedUniqueTask() throws {
  let source = "Water plants\nCall Ana\n"
  let row = try #require(tasks(source: source, filter: .all, priority: "", sort: .fileOrder,
    reverse: false, query: "").rows.last)
  var fields = TaskFields(row: row, source: source)
  fields.text = "Call Eva"
  #expect(fields.apply(to: "Buy flour\n" + source) == "Buy flour\nWater plants\nCall Eva\n")
  #expect(fields.apply(to: "Water plants\nCall Ali\n") == nil)
  #expect(fields.apply(to: source + "Call Ana\n") == nil)
  #expect(fields.deletion(in: "Buy flour\n" + source)?.source == "Buy flour\nWater plants\n")
  #expect(fields.deletion(in: source + "  A new child\n") == nil)
}
