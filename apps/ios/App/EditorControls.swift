import SwiftUI

@MainActor @Observable
final class EditorControls {
  @ObservationIgnored private weak var editor: UITextView?
  @ObservationIgnored private var query: Task<Void, Never>?
  @ObservationIgnored private var anchor: Int?
  @ObservationIgnored private var restoredSelection: NSRange?
  @ObservationIgnored private var applying = false
  @ObservationIgnored private var keyboard = FormattingKeyboard()
  private(set) var actions: [NoteAction] = []
  private(set) var suggestions: [LinkSuggestion] = []
  private(set) var pad = false
  private(set) var selecting = false
  private(set) var hasSelection = false
  private(set) var canShrink = false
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

  func measureKeyboard(_ notification: Notification) {
    if !pad, let editor { keyboard.measure(notification, in: editor) }
  }

  func togglePad() {
    guard let editor else { return }
    pad.toggle()
    selecting = false
    anchor = nil
    keyboard.show(pad, in: editor, controls: self)
    if editor.isFirstResponder { editor.reloadInputViews() }
    else { focus() }
  }

  func refresh() {
    guard let editor, !applying, editor.markedTextRange == nil else { return }
    undoable = editor.undoManager?.canUndo == true
    redoable = editor.undoManager?.canRedo == true
    let range = editor.selectedRange
    guard range.location != NSNotFound else { return }
    hasSelection = range.length > 0
    canShrink = hasSelection && (editor.text as NSString).rangeOfComposedCharacterSequence(at: range.location).length < range.length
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
    restoreSelection()
    refresh()
  }

  func toggleSelection() {
    selecting.toggle()
    anchor = selecting ? editor?.selectedRange.location : nil
  }

  enum Edge { case start, end }

  func move(_ direction: UITextLayoutDirection, edge: Edge? = nil) {
    guard let editor else { return }
    let range = editor.selectedRange
    let movingStart = edge == .start || (edge == nil && anchor == NSMaxRange(range))
    let current = movingStart ? range.location : NSMaxRange(range)
    guard let cursor = editor.position(from: editor.beginningOfDocument, offset: current),
      let next = editor.position(from: cursor, in: direction, offset: 1) else { return }
    var offset = editor.offset(from: editor.beginningOfDocument, to: next)
    let fixed: Int
    switch edge {
    case .start:
      fixed = NSMaxRange(range)
      let limit = range.length == 0 ? fixed : (editor.text as NSString).rangeOfComposedCharacterSequence(at: fixed - 1).location
      offset = min(offset, limit)
    case .end:
      fixed = range.location
      let limit = range.length == 0 ? fixed : NSMaxRange((editor.text as NSString).rangeOfComposedCharacterSequence(at: fixed))
      offset = max(offset, limit)
    case nil:
      fixed = anchor ?? offset
    }
    editor.selectedRange = NSRange(location: min(fixed, offset), length: abs(fixed - offset))
    editor.scrollRangeToVisible(NSRange(location: offset, length: 0))
  }

  func selectAll() { editor?.selectAll(nil) }
  func copy() { editor?.copy(nil) }
  func cut() {
    editor?.cut(nil)
    if selecting { toggleSelection() }
  }
  func paste() {
    editor?.paste(nil)
    if selecting { toggleSelection() }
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
    let count = zip(old, new).prefix { $0.0.utf8.elementsEqual($0.1.utf8) }.count
    let prefix = old.prefix(count)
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
    command { editor in
      editor.replaceRange(range, with: text)
      editor.selectedRange = selection ?? NSRange(location: range.location + text.utf16.count, length: 0)
    }
  }

  func replaceAll(_ query: String, with text: String, matches: [NSRange]) {
    guard let editor, let first = matches.first, let last = matches.last else { return }
    let source = editor.textStorage.string as NSString
    let span = NSUnionRange(first, last)
    guard NSMaxRange(span) <= source.length else { return }
    let replacement = replaceAllLiterals(source: source.substring(with: span), query: query, replacement: text)
    replaceMatch(span, with: replacement, cursor: first.location + text.utf16.count)
  }

  func replaceMatch(_ range: NSRange, with text: String, cursor: Int? = nil) {
    command { editor in
      replaceStorage(range, with: text, in: editor)
      editor.selectedRange = NSRange(location: cursor ?? range.location + text.utf16.count, length: 0)
    }
  }

  // UITextInput can apply keyboard substitutions outside a match when Find has focus.
  private func replaceStorage(_ range: NSRange, with text: String, in editor: UITextView) {
    let storage = editor.textStorage
    let original = (storage.string as NSString).substring(with: range)
    let inserted = NSRange(location: range.location, length: text.utf16.count)
    editor.undoManager?.registerUndo(withTarget: self) { controls in
      if let editor = controls.editor { controls.replaceStorage(inserted, with: original, in: editor) }
    }
    storage.replaceCharacters(in: range, with: text)
    editor.delegate?.textViewDidChange?(editor)
  }

  private func command(_ edit: (UITextView) -> Void) {
    guard let editor else { return }
    applying = true
    let manager = editor.undoManager
    manager?.beginUndoGrouping()
    registerSelection(editor.selectedRange, restore: true)
    edit(editor)
    registerSelection(editor.selectedRange, restore: false)
    manager?.endUndoGrouping()
    applying = false
    selecting = false
    anchor = nil
    editor.scrollRangeToVisible(editor.selectedRange)
    refresh()
  }

  // UITextView selects the union of the undone ranges after all undo actions ran.
  // Restore the selection after that, including for a hardware keyboard shortcut.
  private func registerSelection(_ range: NSRange, restore: Bool) {
    editor?.undoManager?.registerUndo(withTarget: self) { controls in
      controls.registerSelection(range, restore: !restore)
      if restore {
        controls.restoredSelection = range
        DispatchQueue.main.async { [weak controls] in controls?.restoreSelection() }
      }
    }
  }

  private func restoreSelection() {
    guard let editor, let range = restoredSelection else { return }
    restoredSelection = nil
    editor.selectedRange = range
    editor.scrollRangeToVisible(range)
  }
}

private extension UITextView {
  func replaceRange(_ range: NSRange, with text: String) {
    guard let start = position(from: beginningOfDocument, offset: range.location),
      let end = position(from: start, offset: range.length),
      let input = textRange(from: start, to: end) else { return }
    replace(input, withText: text)
  }
}
