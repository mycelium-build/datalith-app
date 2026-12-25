import UIKit

// The keyboard can register an unaccepted completion in its undo group.
// Expose only the edits that reached the document to every responder action.
@MainActor final class EditorHistory: UndoManager {
  private struct Edit {
    var start: Int
    var removed: String
    var inserted: String
    let before: NSRange
    var after: NSRange

    var cost: Int { removed.utf8.count + inserted.utf8.count }
  }

  private weak var view: UITextView?
  private var edits: [Edit] = []
  private var cursor = 0
  private var bytes = 0
  private var lastKey: ContinuousClock.Instant?
  var pendingSelection: NSRange?

  func reset() {
    edits.removeAll()
    cursor = 0
    bytes = 0
    lastKey = nil
    pendingSelection = nil
  }

  func moveSelection(to selection: NSRange) {
    if edits.last?.after != selection { lastKey = nil }
    pendingSelection = nil
  }

  init(_ view: UITextView) {
    self.view = view
    super.init()
    levelsOfUndo = 1
  }

  override var canUndo: Bool { cursor > 0 }
  override var canRedo: Bool { cursor < edits.count }
  override var undoCount: Int { cursor }
  override var redoCount: Int { edits.count - cursor }
  override func undo() { replay(forward: false) }
  override func undoNestedGroup() { undo() }
  override func redo() { replay(forward: true) }

  private func replay(forward: Bool) {
    guard let view, let editor = view.delegate as? SourceEditor.Coordinator,
      view.isEditable, editor.settleInput(view), forward ? canRedo : canUndo else { return }
    guard editor.document.editor === view else { return }
    guard view.text.utf8.elementsEqual(editor.document.value.utf8) else {
      reset()
      return
    }
    let edit = edits[forward ? cursor : cursor - 1]
    let old = forward ? edit.removed : edit.inserted
    let range = NSRange(location: edit.start, length: old.utf16.count)
    guard NSMaxRange(range) <= view.textStorage.length,
      (view.text as NSString).substring(with: range).utf8.elementsEqual(old.utf8)
    else { return }
    lastKey = nil
    pendingSelection = nil
    cursor += forward ? 1 : -1
    editor.replay(in: view, range: range, text: forward ? edit.inserted : edit.removed,
                  selection: forward ? edit.after : edit.before)
  }

  func record(from source: String, to result: String, before: NSRange, after: NSRange, command: Bool) {
    defer { pendingSelection = nil }
    guard !source.utf8.elementsEqual(result.utf8) else { return }
    let old = source as NSString
    let new = result as NSString
    let selection = command ? before : pendingSelection ?? before
    let start: Int
    let end: Int
    let tail: Int
    // Most edits replace exactly the selection or delete just before it.
    let lower = min(selection.location, after.location)
    let upper = NSMaxRange(selection)
    if upper <= old.length, after.location <= new.length,
      old.length - upper == new.length - after.location,
      old.substring(to: lower).utf8.elementsEqual(new.substring(to: lower).utf8),
      old.substring(from: upper).utf8.elementsEqual(new.substring(from: after.location).utf8)
    {
      start = lower
      end = upper
      tail = after.location
    } else {
      let range = Self.difference(source, result)
      start = range.location
      end = NSMaxRange(range)
      tail = new.length - (old.length - end)
    }
    let removed = old.substring(with: NSRange(location: start, length: end - start))
    let inserted = new.substring(with: NSRange(location: start, length: tail - start))
    let edit = Edit(start: start, removed: removed, inserted: inserted, before: selection, after: after)
    for discarded in edits[cursor...] { bytes -= discarded.cost }
    edits.removeLast(edits.count - cursor)
    let key = !command && selection.length == 0 && after.length == 0
      && (removed.isEmpty || inserted.isEmpty) && inserted.count <= 1 && inserted != "\n"
    let now = ContinuousClock.now
    bytes += edit.cost
    if key, let lastKey, now - lastKey < .seconds(2), let previous = edits.last,
      previous.after == selection, previous.removed.isEmpty == removed.isEmpty,
      start == (removed.isEmpty ? previous.start + previous.inserted.utf16.count : previous.start - removed.utf16.count)
    {
      let i = edits.count - 1
      edits[i].start = min(previous.start, start)
      edits[i].removed = removed + previous.removed
      edits[i].inserted += inserted
      edits[i].after = after
    } else {
      edits.append(edit)
    }
    lastKey = key ? now : nil
    while edits.count > 1 && (edits.count > 500 || bytes > 8 * 1024 * 1024) {
      bytes -= edits.removeFirst().cost
    }
    cursor = edits.count
  }

  static func difference(_ old: String, _ new: String) -> NSRange {
    func matching<A: Sequence, B: Sequence>(_ a: A, _ b: B) -> Int
    where A.Element == Character, B.Element == Character {
      var count = 0
      for (lhs, rhs) in zip(a, b) {
        guard lhs.utf8.elementsEqual(rhs.utf8) else { break }
        count += lhs.utf16.count
      }
      return count
    }
    let prefix = matching(old, new)
    let before = old as NSString
    let suffix = matching(before.substring(from: prefix).reversed(),
                          (new as NSString).substring(from: prefix).reversed())
    return NSRange(location: prefix, length: before.length - prefix - suffix)
  }
}
