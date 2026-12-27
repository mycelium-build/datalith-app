import SwiftUI

@MainActor @Observable
final class EditorControls {
  @ObservationIgnored private weak var editor: UITextView?
  @ObservationIgnored private var query: Task<Void, Never>?
  @ObservationIgnored private var anchor: Int?
  @ObservationIgnored private var applying = false
  private(set) var actions: [NoteAction] = []
  private(set) var suggestions: [LinkSuggestion] = []
  private(set) var pad = false
  private(set) var selecting = false
  private(set) var undoable = false
  private(set) var redoable = false
  private(set) var indentation = ListIndentation(canIndent: false, canOutdent: false)
  private let path: String
  private let catalog: MobileCatalog

  init(path: String, catalog: MobileCatalog) {
    self.path = path
    self.catalog = catalog
  }

  func connect(_ editor: UITextView) { self.editor = editor }
  func resign() { editor?.resignFirstResponder() }

  func focus() {
    guard let editor else { return }
    editor.becomeFirstResponder()
    editor.scrollRangeToVisible(editor.selectedRange)
    refresh()
  }

  func togglePad() {
    guard let editor else { return }
    pad.toggle()
    selecting = false
    anchor = nil
    editor.inputView = pad ? UIView(frame: .zero) : nil
    editor.reloadInputViews()
    focus()
  }

  func refresh() {
    guard let editor, !applying, editor.markedTextRange == nil else { return }
    undoable = editor.undoManager?.canUndo == true
    redoable = editor.undoManager?.canRedo == true
    let range = editor.selectedRange
    guard range.location != NSNotFound else { return }
    let start = UInt32(range.location)
    let end = UInt32(NSMaxRange(range))
    let source = editor.text ?? ""
    let styles = activeStyles(source: source, start: start, end: end)
    var active = activeNoteActions(source: source, start: start, end: end)
    if styles.bold { active.append(.bold) }
    if styles.italic { active.append(.italic) }
    if styles.link { active.append(.wikiLink) }
    actions = active
    indentation = listIndentation(source: source, start: start, end: end)
    query?.cancel()
    if range.length != 0 || !source.contains("[[") {
      suggestions = []
      return
    }
    query = Task { [catalog, path] in
      try? await Task.sleep(for: .milliseconds(90))
      guard !Task.isCancelled else { return }
      let results = await Task.detached {
        catalog.linkSuggestions(current: path, source: source, cursor: start)
      }.value
      if !Task.isCancelled { suggestions = results }
    }
  }

  func accept(_ item: LinkSuggestion) {
    guard let editor else { return }
    apply(catalog.acceptLink(current: path, source: editor.text,
      cursor: UInt32(editor.selectedRange.location), path: item.path))
  }

  func format(_ action: NoteAction) {
    guard let editor else { return }
    let range = editor.selectedRange
    apply(applyNoteAction(source: editor.text, start: UInt32(range.location),
      end: UInt32(NSMaxRange(range)), action: action))
  }

  func indent(outdent: Bool) {
    guard let editor else { return }
    let range = editor.selectedRange
    apply(indentList(source: editor.text, start: UInt32(range.location),
      end: UInt32(NSMaxRange(range)), outdent: outdent))
  }

  func continueItem(_ range: NSRange) -> Bool {
    guard let editor, !applying, range.length == 0, editor.markedTextRange == nil,
      editor.undoManager?.isUndoing != true, editor.undoManager?.isRedoing != true,
      let edit = continueList(source: editor.text, cursor: UInt32(range.location))
    else { return false }
    apply(edit)
    return true
  }

  func history(redo: Bool) {
    if redo { editor?.undoManager?.redo() } else { editor?.undoManager?.undo() }
    refresh()
  }

  func toggleSelection() {
    selecting.toggle()
    anchor = selecting ? editor?.selectedRange.location : nil
  }

  func move(_ direction: UITextLayoutDirection) {
    guard let editor else { return }
    let range = editor.selectedRange
    let current = anchor == NSMaxRange(range) ? range.location : NSMaxRange(range)
    guard let cursor = editor.position(from: editor.beginningOfDocument, offset: current),
      let next = editor.position(from: cursor, in: direction, offset: 1) else { return }
    let offset = editor.offset(from: editor.beginningOfDocument, to: next)
    let start = anchor ?? offset
    editor.selectedRange = NSRange(location: min(start, offset), length: abs(start - offset))
    editor.scrollRangeToVisible(NSRange(location: offset, length: 0))
  }

  func deleteLine() {
    guard let editor else { return }
    let range = (editor.text as NSString).lineRange(for: editor.selectedRange)
    replace(range, with: "")
  }

  func backspace() { editor?.deleteBackward() }
  func enter() {
    guard let editor, !continueItem(editor.selectedRange) else { return }
    editor.insertText("\n")
  }

  func insert(_ text: String) {
    guard let editor else { return }
    replace(editor.selectedRange, with: text)
  }

  func jump(_ offset: Int) {
    guard let editor else { return }
    editor.selectedRange = NSRange(location: min(offset, editor.text.utf16.count), length: 0)
    focus()
  }

  func highlight(_ range: NSRange) {
    editor?.scrollRangeToVisible(range)
  }

  /// Send only the changed range to the system so Undo restores one command.
  private func apply(_ edit: EditorChange?) {
    guard let editor, let edit else { return }
    let old = editor.text ?? ""
    let new = edit.source
    let prefix = old.commonPrefix(with: new, options: .literal)
    let left = old.dropFirst(prefix.count)
    let right = new.dropFirst(prefix.count)
    let suffix = zip(left.reversed(), right.reversed()).prefix(while: {
      $0.0.utf8.elementsEqual($0.1.utf8)
    }).count
    let range = NSRange(location: prefix.utf16.count, length: left.dropLast(suffix).utf16.count)
    replace(range, with: String(right.dropLast(suffix)),
      selection: NSRange(location: Int(edit.start), length: Int(edit.end - edit.start)))
  }

  func replace(_ range: NSRange, with text: String, selection: NSRange? = nil) {
    guard let editor, let start = editor.position(from: editor.beginningOfDocument, offset: range.location),
      let end = editor.position(from: start, offset: range.length),
      let input = editor.textRange(from: start, to: end) else { return }
    applying = true
    editor.replace(input, withText: text)
    editor.selectedRange = selection ?? NSRange(location: range.location + text.utf16.count, length: 0)
    applying = false
    selecting = false
    anchor = nil
    editor.scrollRangeToVisible(editor.selectedRange)
    refresh()
  }
}
