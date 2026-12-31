import Foundation
import Testing

@testable import DatalithDuo

@Test func filteringTasksKeepsTheNextRowInDisplayOrder() {
  let order: [UInt64] = [9, 3, 5, 1, 8, 6]
  #expect(taskAfterFiltering(5, order: order, remaining: [3, 8, 6]) == 8)
  #expect(taskAfterFiltering(5, order: order, remaining: [9, 3]) == 3)
  #expect(taskAfterFiltering(5, order: order, remaining: []) == nil)
  #expect(taskAfterFiltering(5, order: order, remaining: [5, 1]) == 5)
}

@Test func theUndatedFilterExcludesDatedTasks() {
  var filters = TaskFilters()
  filters.deadline = .none
  let list = filters.list("Water plants\nSow basil due:2026-03-08", collapsed: [], query: "", doneLast: false)
  #expect(list.rows.map(\.line) == [0])
}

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

@MainActor @Test func taskSavesRecoverAfterAnExternalChange() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Garden.todotxt")
  var shown = "Water plants\nCall Ana\n"
  try shown.write(to: file, atomically: true, encoding: .utf8)
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Garden.todotxt"])
  let writes = TaskWrites()

  func setPriority(_ priority: String) async throws {
    let list = tasks(source: shown, filter: .all, priority: "", sort: .fileOrder, reverse: false, query: "")
    var fields = TaskFields(row: try #require(list.rows.last), source: shown)
    fields.priority = priority
    let next = try #require(fields.apply(to: shown))
    var finished = false
    writes.submit(next, original: shown, reapply: fields.apply, entry: entry, vault: folder.vault) { document in
      if case .text(let text) = document.content { shown = text }
      finished = true
    } failed: { _ in finished = true }
    for _ in 0..<100 where !finished { try await Task.sleep(for: .milliseconds(20)) }
    try #require(finished)
    #expect(writes.pending == nil)
    #expect(shown == (try? String(contentsOf: file, encoding: .utf8)))
  }

  try ("Buy flour\n" + shown).write(to: file, atomically: true, encoding: .utf8)
  try await setPriority("B")
  #expect(shown == "Buy flour\nWater plants\n(B) Call Ana\n")
  let changed = "Buy flour\nWater plants\nCall Ali\n"
  try changed.write(to: file, atomically: true, encoding: .utf8)
  try await setPriority("C")
  #expect(shown == changed)
  try await setPriority("A")
  #expect(shown == "Buy flour\nWater plants\n(A) Call Ali\n")
}

@Test func taskBarKeepsMetadataAndAppendsSiblingsInOrder() throws {
  let source = "2026-03-12 Plant seeds +Garden @Home ref:77 due:2026-04-04\r\n  Dig\r\nNext"
  let row = try #require(tasks(source: source, filter: .all, priority: "", sort: .fileOrder,
    reverse: false, query: "").rows.first)
  var draft = NewTask(editing: row, source: source)
  #expect(draft.text == "Plant seeds" && draft.project == "+Garden" && draft.context == "@Home")
  draft.text = "Sow peas"
  draft.priority = "A"
  draft.due = "2026-04-06"
  let stored = try PropertyListEncoder().encode(draft)
  let restored = try PropertyListDecoder().decode(NewTask.self, from: stored)
  var result = try #require(restored.editedFields()?.apply(to: source))
  let parent = "(A) 2026-03-12 Sow peas +Garden @Home ref:77 due:2026-04-06"
  #expect(result == parent + "\r\n  Dig\r\nNext")
  for name in ["Water", "Label", "Cover"] {
    var child = NewTask()
    child.target = .init(line: 0, original: result, parent: draft.text)
    child.text = name
    child.priority = "B"
    result = try #require(child.addingChild(to: result, today: "2026-03-13"))
  }
  let children = ["Water", "Label", "Cover"].map { "  (B) 2026-03-13 " + $0 }
  #expect(result == ([parent, "  Dig"] + children + ["Next"]).joined(separator: "\r\n"))
}

@MainActor @Test func queuedAdditionsRecognizeAPartialSave() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let file = root.appending(path: "Garden.todotxt")
  let base = "Garden\n"
  let first = addTask(source: base, input: "Water")
  let both = addTask(source: first, input: "Call")
  try first.write(to: file, atomically: true, encoding: .utf8)
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  let entry = try #require(folder.files["Garden.todotxt"])
  let writes = TaskWrites()
  for (input, next) in [("Water", first), ("Call", both)] {
    writes.submit(next, original: base, reapply: { addTask(source: $0, input: input) },
      entry: entry, vault: folder.vault, updated: { _ in }, failed: { Issue.record($0) })
  }
  for _ in 0..<100 where writes.pending != nil { try await Task.sleep(for: .milliseconds(20)) }
  #expect(writes.pending == nil)
  #expect(try String(contentsOf: file, encoding: .utf8) == both)
}

@Test func typedPriorityAndTagsWinForTasksAndChildren() throws {
  var draft = NewTask()
  draft.text = "(A) Appeler +Été rec:1w"
  draft.project = "+Autre"
  draft.priority = "B"
  draft.context = "@" + taskTagSlug(query: " @ Café  du coin ")
  draft.due = "2027-03-01"
  let body = "Appeler +Été rec:1w @Café-du-coin due:2027-03-01"
  #expect(draft.input == "(A) \(TaskDate.today) \(body)")
  let source = "Parent\r\n  Child\r\n    Grandchild"
  draft.target = .init(line: 0, original: source, parent: "Parent")
  let change = try #require(draft.childInsertion(in: source, today: "2027-02-28"))
  #expect(change.line == 3)
  #expect(change.source == source + "\r\n  (A) 2027-02-28 \(body)")
  #expect(draft.childInsertion(in: "Changed", today: "2027-02-28") == nil)
}
