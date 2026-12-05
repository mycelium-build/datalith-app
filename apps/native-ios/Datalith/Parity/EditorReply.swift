import UIKit

// The registry of EditorReply (architecture §2.6, §2.7, §12.7): what the note editor (NoteEditor.swift)
// does with each reply of the core's EditorSession, in the same main-thread turn. The widget's text is the truth; the core writes
// into it only through a plan the shell asked for. Undo is the text view's own undo manager (the
// platform owns the history on iOS): each plan is one undo group, and Undo and Redo come back as
// SystemUndo and SystemRedo. A new reply fails this build until it is handled here.

extension EditPlan {
  /// Every edit inside a text of `length`, in descending order, and the selection inside the
  /// result.
  func fits(_ length: Int) -> Bool {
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

extension EditorLink {
  /// The session's reply to a command, applied at once.
  func handle(_ reply: EditorReply) {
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
}
