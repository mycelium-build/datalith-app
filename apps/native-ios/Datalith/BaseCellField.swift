import SwiftUI

/// The cell in editing: its field takes the keyboard; Return or a tap elsewhere commits the text,
/// Escape cancels.
struct BaseCellField: UIViewRepresentable {
  let editor: BaseCellEditor
  let dispatch: (Action) -> Void

  final class Field: UITextField, UITextFieldDelegate, UIGestureRecognizerDelegate {
    var submit: (String) -> Void = { _ in }
    var cancel: () -> Void = {}
    private lazy var outside = UITapGestureRecognizer(target: self, action: #selector(save))
    private var shown: NSObjectProtocol?

    /// Once the keyboard is up, the table scrolls the field above it: the app draws under the
    /// keyboard, so nothing else moves it.
    private func avoidKeyboard() {
      if let shown { NotificationCenter.default.removeObserver(shown) }
      shown = NotificationCenter.default.addObserver(
        forName: UIResponder.keyboardDidChangeFrameNotification, object: nil, queue: .main
      ) { [weak self] note in
        guard let self, self.isFirstResponder, let window = self.window,
          let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        let top = window.convert(end, from: nil).minY - 8
        let field = self.convert(self.bounds, to: window)
        guard field.maxY > top else { return }
        // The nearest scroll view that scrolls up and down: the table's, not its sideways one.
        var view = self.superview
        while let current = view {
          if let scroll = current as? UIScrollView, scroll.contentSize.height > scroll.bounds.height + 1 {
            scroll.setContentOffset(
              CGPoint(x: scroll.contentOffset.x, y: scroll.contentOffset.y + field.maxY - top), animated: true)
            return
          }
          view = current.superview
        }
      }
    }
    deinit { if let shown { NotificationCenter.default.removeObserver(shown) } }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      outside.view?.removeGestureRecognizer(outside)
      guard let window else { return }
      outside.delegate = self
      outside.cancelsTouchesInView = false
      window.addGestureRecognizer(outside)
      avoidKeyboard()
      becomeFirstResponder()
      selectedTextRange = textRange(from: beginningOfDocument, to: endOfDocument)
    }
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      guard let target = touch.view else { return false }
      return !target.isDescendant(of: self)
    }
    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool { true }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      save()
      return false
    }
    /// Escape, from the core's table (`Cell` scope); Return is the field's own.
    override var keyCommands: [UIKeyCommand]? {
      Keys.scope(.cell).filter { $0.id == .cellCancel }.map { shortcut in
        let escape = UIKeyCommand(input: shortcut.input, modifierFlags: shortcut.flags, action: #selector(discard))
        escape.wantsPriorityOverSystemBehavior = true
        return escape
      }
    }
    @objc func save() { submit(text ?? "") }
    @objc func discard() { cancel() }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.delegate = field
    field.text = editor.text
    field.adjustsFontForContentSizeCategory = true
    field.accessibilityLabel = editor.label
    field.accessibilityIdentifier = "base.cellEditor"
    if editor.numeric {
      field.keyboardType = UIDevice.current.userInterfaceIdiom == .pad ? .numbersAndPunctuation : .decimalPad
    }
    field.returnKeyType = .done
    field.autocapitalizationType = .none
    field.borderStyle = .roundedRect
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    field.submit = { dispatch(.baseCellCommitted(text: $0)) }
    field.cancel = { dispatch(.baseCellCancelled) }
  }
}
