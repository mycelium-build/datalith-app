import UIKit

// The registry of EditorReply (architecture §2.6, §2.7, §12.7), with the note editor's widget: a
// UITextView that reports every change to the core's EditorSession and applies the plans the
// session hands back, in the same main-thread turn. The widget's text is the truth; the core writes
// into it only through a plan the shell asked for. Undo is the text view's own undo manager (the
// platform owns the history on iOS): each plan is one undo group, and Undo and Redo come back as
// SystemUndo and SystemRedo. A new reply fails this build until it is handled here.

extension NSRange {
  fileprivate var core: TextRange {
    TextRange(start: UInt32(location), end: UInt32(location + length))
  }
}

extension TextRange {
  fileprivate var range: NSRange {
    let from = Int(min(start, end))
    return NSRange(location: from, length: Int(max(start, end)) - from)
  }
}

/// One note in editing: the session of its generation and the text view that shows it. Every
/// report and every command for this widget goes through it.
@MainActor final class EditorLink {
  let session: EditorSession
  private(set) weak var view: EditorTextView?
  /// A plan is being written into the view: its intermediate states are not reported.
  private var applying = false
  /// The view's text changed since the last report.
  private var textChanged = false
  private var reportedSelection: TextRange
  private var reportedComposing = false
  private var reportedUndo = UndoAvailability(canUndo: false, canRedo: false)
  /// Each text report's length and the time the core's `text_changed` took (the typing budget).
  static var onTextReport: ((Int, UInt64) -> Void)?

  /// A link over `view`, which shows `session`'s text and selection.
  init(session: EditorSession, view: EditorTextView) {
    self.session = session
    self.view = view
    reportedSelection = view.selectedRange.core
    view.link = self
    // Every change of the characters, including one UIKit reports to the delegate later (or not
    // at all, as an edit made on the text storage): the next report sends the text.
    NotificationCenter.default.addObserver(
      self, selector: #selector(storageEdited(_:)), name: NSTextStorage.didProcessEditingNotification,
      object: view.textStorage)
    if let manager = view.undoManager {
      // The undo manager's availability changes after the change that caused it (a typing group
      // closes at the end of the turn): it is reported when it settles.
      for name in [
        NSNotification.Name.NSUndoManagerDidCloseUndoGroup, .NSUndoManagerDidUndoChange,
        .NSUndoManagerDidRedoChange,
      ] {
        NotificationCenter.default.addObserver(
          self, selector: #selector(undoChanged), name: name, object: manager)
      }
    }
  }

  @objc private func storageEdited(_ note: Notification) {
    if let storage = note.object as? NSTextStorage, storage.editedMask.contains(.editedCharacters) {
      textChanged = true
    }
  }

  @objc private func undoChanged() {
    // The undo manager may post from inside a change, before the text view has it.
    DispatchQueue.main.async { [weak self] in self?.report() }
  }

  /// The text view changed its text (its delegate's `textViewDidChange`).
  func changed() {
    textChanged = true
    if !applying { report() }
  }

  /// Tells the session what the view shows now: the whole text when it changed, the selection,
  /// the composition or the undo manager's availability otherwise. Called after every change and
  /// before every command and action, so the core always acts on the text on screen.
  func report() {
    guard let view, !applying else { return }
    let selection = view.selectedRange.core
    let composing = view.markedTextRange != nil
    let manager = view.undoManager
    let undo = UndoAvailability(
      canUndo: manager?.canUndo ?? false, canRedo: manager?.canRedo ?? false)
    if textChanged || undo != reportedUndo {
      textChanged = false
      let text = view.text ?? ""
      let started = DispatchTime.now().uptimeNanoseconds
      session.textChanged(
        input: EditorInput(
          text: text, selection: selection, composing: composing, platformUndo: undo,
          // The undo manager groups a paste as its own step: the flag is the core's stack's.
          paste: false))
      Self.onTextReport?(text.utf16.count, DispatchTime.now().uptimeNanoseconds - started)
      view.textReported(text, composing)
    } else if selection != reportedSelection || composing != reportedComposing {
      session.selectionChanged(selection: selection, composing: composing)
    }
    reportedSelection = selection
    reportedComposing = composing
    reportedUndo = undo
  }

  /// A key of the keyboard bar, or its hardware shortcut: marked text is committed first, then the
  /// reply is applied at once.
  func command(_ id: CommandId) {
    if let view, view.markedTextRange != nil { view.unmarkText() }
    report()
    handle(session.command(id: id))
  }

  /// A suggestion chip: `[[target]]` replaces the wiki link being typed at the caret.
  func accept(_ target: String) {
    if let view, view.markedTextRange != nil { view.unmarkText() }
    report()
    if let plan = session.acceptSuggestion(target: target) { apply(plan) }
  }

  /// Return at a caret with no marked text: the core's list rules, or nil to let the text view
  /// insert its plain line break.
  func planReturn() -> EditPlan? {
    report()
    return session.planReturn()
  }

  private func handle(_ reply: EditorReply) {
    switch reply {
    case .apply(let plan):
      apply(plan)
    // The platform owns the history (UndoOwner.Platform): the text view's undo manager.
    case .systemUndo:
      view?.undoManager?.undo()
      report()
    case .systemRedo:
      view?.undoManager?.redo()
      report()
    // Nothing to change in the text: ✓ goes back to reading through the core.
    case .nothing:
      report()
    }
  }

  /// Applies `plan` as one undo step (its edits in descending order, then its selection) and
  /// reports the text it leads to. A plan that no longer fits the text is dropped.
  func apply(_ plan: EditPlan) {
    guard let view, plan.fits(view.textStorage.length) else { return }
    let manager = view.undoManager
    applying = true
    manager?.beginUndoGrouping()
    for edit in plan.edits {
      let range = NSRange(location: Int(edit.start), length: Int(edit.end - edit.start))
      guard let start = view.position(from: view.beginningOfDocument, offset: range.location),
        let end = view.position(from: start, offset: range.length),
        let input = view.textRange(from: start, to: end)
      else { continue }
      view.replace(input, withText: edit.replacement)
    }
    view.selectedRange = plan.selection.range
    manager?.endUndoGrouping()
    applying = false
    textChanged = true
    report()
    view.scrollRangeToVisible(view.selectedRange)
  }
}

extension EditPlan {
  /// Every edit inside a text of `length`, in descending order, and the selection inside the
  /// result.
  fileprivate func fits(_ length: Int) -> Bool {
    var limit = length
    var after = length
    for edit in edits {
      let start = Int(edit.start)
      let end = Int(edit.end)
      if start > end || end > limit { return false }
      limit = start
      after += edit.replacement.utf16.count - (end - start)
    }
    return Int(selection.start) <= after && Int(selection.end) <= after
  }
}

/// The note's text view. ⌘B, ⌘I and ⌘K (the catalog's shortcuts of the keyboard bar's keys) and the
/// system's Bold and Italic are the core's commands; ⌘E and Escape are ✓. ⌘Z and ⇧⌘Z are the
/// text view's own undo manager.
final class EditorTextView: UITextView, DocumentShortcutSource {
  weak var link: EditorLink?
  /// Where on screen the line of the caret goes when the view first lays out (a double tap in
  /// reading keeps the tapped line where it was).
  var initialCaretY: CGFloat?
  var focusOnOpen = false
  /// A text the view showed has reached the session: `text` (and whether it was `composing`).
  var textReported: (String, _ composing: Bool) -> Void = { _, _ in }
  private var lastViewport = CGSize.zero

  /// The keyboard bar's keys that have a shortcut, and ✓, from the catalog.
  private static let commands: [CommandEntry] = catalog(locale: "en").commands
  /// The editing commands whose catalog shortcut the text view takes (Undo and Redo are the undo
  /// manager's own ⌘Z and ⇧⌘Z).
  private static let shortcuts: Set<CommandId> = [
    .editorBold, .editorItalic, .editorWikilink, .editorHeading, .editorTask, .editorIndent,
    .editorOutdent,
  ]

  override var keyCommands: [UIKeyCommand]? {
    guard link != nil else { return nil }
    var keys: [UIKeyCommand] = []
    for entry in Self.commands where Self.shortcuts.contains(entry.id) {
      guard let input = entry.shortcut else { continue }
      keys.append(key(input, .command, #selector(runShortcut(_:)), entry))
    }
    if let done = Self.commands.first(where: { $0.id == .editorDone }) {
      keys.append(key("e", .command, #selector(finish(_:)), done))
      keys.append(key(UIKeyCommand.inputEscape, [], #selector(finish(_:)), done))
    }
    return keys
  }

  private func key(
    _ input: String, _ flags: UIKeyModifierFlags, _ action: Selector, _ entry: CommandEntry
  ) -> UIKeyCommand {
    let command = UIKeyCommand(
      action: action, input: input, modifierFlags: flags, propertyList: entry.key)
    command.discoverabilityTitle = entry.label
    command.wantsPriorityOverSystemBehavior = true
    return command
  }

  override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    let own: Set<Selector> = [
      #selector(runShortcut(_:)), #selector(finish(_:)), #selector(toggleBoldface(_:)),
      #selector(toggleItalics(_:)),
    ]
    if own.contains(action) { return isEditable && link != nil }
    return super.canPerformAction(action, withSender: sender)
  }

  @objc private func runShortcut(_ sender: UIKeyCommand) {
    guard let key = sender.propertyList as? String,
      let entry = Self.commands.first(where: { $0.key == key })
    else { return }
    link?.command(entry.id)
  }

  @objc private func finish(_ sender: Any?) { link?.command(.editorDone) }
  override func toggleBoldface(_ sender: Any?) { link?.command(.editorBold) }
  override func toggleItalics(_ sender: Any?) { link?.command(.editorItalic) }

  override func accessibilityPerformEscape() -> Bool {
    guard let link else { return super.accessibilityPerformEscape() }
    link.command(.editorDone)
    return true
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard window != nil else { return }
    if focusOnOpen {
      focusOnOpen = false
      // Let the reader finish its gesture before the mounted editor takes focus.
      DispatchQueue.main.async { [weak self] in
        guard let self, window != nil else { return }
        focusOnOpen = !becomeFirstResponder()
        revealCaret()
      }
    }
    guard lastViewport != bounds.size else { return }
    lastViewport = bounds.size
    revealCaret()
  }

  /// Scrolls the caret into view; the first time, to the line a double tap in reading left there.
  func revealCaret() {
    guard let selection = selectedTextRange, isFirstResponder else { return }
    if let y = initialCaretY, bounds.width > 0, bounds.height > 0 {
      initialCaretY = nil
      if let manager = textLayoutManager { manager.ensureLayout(for: manager.documentRange) }
      let rect = caretRect(for: selection.end)
      let viewportY = min(y, max(0, bounds.height - adjustedContentInset.bottom - rect.height - 5))
      let bottom = max(0, contentSize.height - bounds.height + adjustedContentInset.bottom)
      setContentOffset(
        CGPoint(x: 0, y: min(bottom, max(0, rect.minY - viewportY))), animated: false)
    }
    let rect = caretRect(for: selection.end).insetBy(dx: 0, dy: -5)
    scrollRectToVisible(rect, animated: false)
  }
}
