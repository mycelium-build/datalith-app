import SwiftUI

struct BaseCellField: UIViewRepresentable {
  @Environment(\.themeRevision) private var themeRevision
  @Bindable var state: BasePresentation
  let label: String
  let numeric: Bool
  let commit: () -> Void

  final class Field: UITextField, UITextFieldDelegate, UIGestureRecognizerDelegate, DocumentShortcutSource {
    var barThemeRevision: Int?
    var submit: () -> Void = {}
    var cancel: () -> Void = {}
    var change: (String) -> Void = { _ in }
    private lazy var outside = UITapGestureRecognizer(target: self, action: #selector(save))
    override func didMoveToWindow() {
      super.didMoveToWindow()
      outside.view?.removeGestureRecognizer(outside)
      guard let window else { return }
      outside.delegate = self
      outside.cancelsTouchesInView = false
      window.addGestureRecognizer(outside)
      becomeFirstResponder()
      selectedTextRange = textRange(from: beginningOfDocument, to: endOfDocument)
    }
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch)
      -> Bool
    {
      guard let target = touch.view else { return false }
      return !target.isDescendant(of: self)
        && !(inputAccessoryView.map { target.isDescendant(of: $0) } ?? false)
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      submit()
      return false
    }
    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool { true }
    override var keyCommands: [UIKeyCommand]? {
      let escape = UIKeyCommand(
        input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(discard))
      escape.discoverabilityTitle = "Cancel cell edit"
      escape.wantsPriorityOverSystemBehavior = true
      return [escape]
    }
    @objc func save() { submit() }
    @objc func discard() { cancel() }
    @objc func changed() { change(text ?? "") }
    override var intrinsicContentSize: CGSize {
      CGSize(width: UIView.noIntrinsicMetric, height: super.intrinsicContentSize.height)
    }
  }

  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.delegate = field
    field.text = state.draft
    field.adjustsFontForContentSizeCategory = true
    field.accessibilityLabel = label
    field.accessibilityIdentifier = "base.cellEditor"
    // The iPad decimal pad uses a modal popover that consumes the first outside tap.
    // Its full numeric layout keeps the surrounding cells and header interactive.
    if numeric {
      field.keyboardType = UIDevice.current.userInterfaceIdiom == .pad ? .numbersAndPunctuation : .decimalPad
    }
    field.returnKeyType = .done
    field.autocapitalizationType = .none
    field.borderStyle = .roundedRect
    field.addTarget(field, action: #selector(Field.changed), for: .editingChanged)
    let bar = UIToolbar()
    let close = UIBarButtonItem(
      image: UIImage(named: "close"), style: .plain, target: field, action: #selector(Field.discard)
    )
    close.accessibilityLabel = "Cancel edit"
    let done = UIBarButtonItem(
      image: UIImage(named: "check"), style: .plain, target: field, action: #selector(Field.save))
    done.accessibilityLabel = "Commit edit"
    if #available(iOS 26, *) {
      close.hidesSharedBackground = true
      done.hidesSharedBackground = true
    }
    bar.items = [.flexibleSpace(), close, done]
    bar.sizeToFit()
    field.inputAccessoryView = bar
    return field
  }

  func updateUIView(_ field: Field, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.textColor = UIColor(Theme.ink)
    if field.barThemeRevision != themeRevision, let bar = field.inputAccessoryView as? UIToolbar {
      field.barThemeRevision = themeRevision
      let appearance = UIToolbarAppearance()
      appearance.configureWithOpaqueBackground()
      appearance.backgroundColor = UIColor(Theme.canvas)
      appearance.shadowColor = UIColor(Theme.border)
      bar.standardAppearance = appearance
      bar.compactAppearance = appearance
      bar.scrollEdgeAppearance = appearance
      bar.compactScrollEdgeAppearance = appearance
      bar.tintColor = UIColor(Theme.ink)
    }
    field.submit = commit
    field.cancel = { state.cancel() }
    field.change = { state.draft = $0 }
  }
}
