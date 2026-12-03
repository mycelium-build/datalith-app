import SwiftUI

/// A Base's YAML definition in editing: the old editor, its save and its toolbar, until S6 moves
/// the definition onto the core's EditorSession. Notes are edited in `NoteSourceEditor`.
struct DefinitionEditor: View {
  let model: AppModel
  let controls: EditorControls

  var body: some View {
    SourceEditor(model: model, controls: controls)
      .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { event in
        guard let editor = controls.editor, editor.isFirstResponder,
          let window = editor.window,
          let frame = event.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect
        else { return }
        let local = window.convert(frame, from: window.screen.coordinateSpace)
        controls.keyboardVisible = window.bounds.intersection(local).height > window.safeAreaInsets.bottom
      }
      .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
        controls.keyboardVisible = false
      }
      .onDisappear { controls.keyboardVisible = false }
  }
}

@Observable @MainActor
final class EditorControls {
  var keyboardVisible = false

  @ObservationIgnored weak var editor: UITextView?
  var finish: () -> Void = {}

  func apply(_ action: String) {
    guard let editor else { return }
    if action == "Done" {
      finish()
      return
    }
    if action == "Undo" {
      editor.undoManager?.undo()
      return
    }
    if action == "Redo" {
      editor.undoManager?.redo()
      return
    }
  }
}

/// The formatting items scroll independently of Done on narrow keyboards.
private final class EditorToolbar: UIToolbar {
  private let strip = UIScrollView()
  private let actions = UIToolbar()
  private let controls: EditorControls
  private var shown = false
  private var itemWidth: CGFloat = 0

  init(controls: EditorControls) {
    self.controls = controls
    super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 48))
    autoresizingMask = [.flexibleWidth]
    accessibilityIdentifier = "editor.toolbar"
    let done = Theme.barItem("check", label: "Done", id: "editor.done") { [weak controls] in controls?.finish() }
    items = [.flexibleSpace(), done]
    strip.showsHorizontalScrollIndicator = false
    strip.addSubview(actions)
    addSubview(strip)
    updateTheme()
  }
  required init?(coder: NSCoder) { nil }

  func updateTheme() {
    Theme.style(self, surface: UIColor(Theme.canvas))
    let appearance = UIToolbarAppearance()
    appearance.configureWithTransparentBackground()
    actions.standardAppearance = appearance
    actions.scrollEdgeAppearance = appearance
    actions.compactAppearance = appearance
    actions.compactScrollEdgeAppearance = appearance
    actions.tintColor = tintColor
  }

  func updateItems() {
    guard !shown else { return }
    shown = true
    let buttons = [("Undo", "undo"), ("Redo", "undo")].map { label, icon in
      Theme.barItem(icon, label: label, id: "editor." + label.lowercased(), flipped: label == "Redo") {
        [weak controls] in controls?.apply(label)
      }
    }
    actions.items = buttons
    // UIKit adds spacing outside each item. Let the whole toolbar extend past
    // the viewport so its trailing actions scroll into view instead of overflowing.
    itemWidth = buttons.reduce(32) { $0 + $1.width + 24 }
    strip.contentOffset = .zero
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let inset = safeAreaInsets
    strip.frame = CGRect(x: inset.left, y: 0, width: max(0, bounds.width - inset.left - inset.right - 72),
                         height: bounds.height)
    actions.frame = CGRect(x: 0, y: 0, width: itemWidth, height: bounds.height)
    strip.contentSize = actions.bounds.size
    bringSubviewToFront(strip)
  }
}

private final class CaretTextView: UITextView, DocumentShortcutSource {
  var focusOnOpen = false
  weak var controls: EditorControls?
  private var lastViewport = CGSize.zero

  override var keyCommands: [UIKeyCommand]? {
    let shortcuts: [(String, UIKeyModifierFlags)] = [("e", .command), (UIKeyCommand.inputEscape, [])]
    return shortcuts.map { input, flags in
      let command = UIKeyCommand(input: input, modifierFlags: flags, action: #selector(finishEditing(_:)))
      command.discoverabilityTitle = "Done"
      command.wantsPriorityOverSystemBehavior = true
      return command
    }
  }

  override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    if action == #selector(finishEditing(_:)) { return isEditable && controls != nil }
    return super.canPerformAction(action, withSender: sender)
  }

  @objc private func finishEditing(_ sender: Any?) { controls?.finish() }

  override func accessibilityPerformEscape() -> Bool {
    guard let controls else { return super.accessibilityPerformEscape() }
    controls.finish()
    return true
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard window != nil else { return }
    if focusOnOpen {
      focusOnOpen = false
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

  func revealCaret() {
    guard let selection = selectedTextRange, isFirstResponder else { return }
    scrollRectToVisible(caretRect(for: selection.end).insetBy(dx: 0, dy: -5), animated: false)
  }
}

private struct SourceEditor: UIViewRepresentable {
  let model: AppModel
  let controls: EditorControls
  @Environment(\.colorScheme) var scheme
  @Environment(\.themeRevision) var appearance
  @Environment(\.dynamicTypeSize) var size

  final class Coordinator: NSObject, UITextViewDelegate {
    let model: AppModel
    var lastSize: DynamicTypeSize?
    var appearance = -1
    var lastScheme: ColorScheme?
    init(_ model: AppModel) { self.model = model }
    func textViewDidChangeSelection(_ textView: UITextView) {
      DispatchQueue.main.async { (textView as? CaretTextView)?.revealCaret() }
    }
    func textViewDidChange(_ view: UITextView) {
      model.edited(view.text)
      if view.markedTextRange == nil { style(view) }
    }

    func style(_ view: UITextView) {
      let storage = view.textStorage
      let all = NSRange(location: 0, length: storage.length)
      let body = ThemeFonts.ui(.code, traits: view.traitCollection)
      let ink = Theme.ui("highlight:editor.foreground", fallback: UIColor(Theme.ink))
      view.backgroundColor = Theme.ui("highlight:editor.background", fallback: UIColor(Theme.canvas))
      view.tintColor = Theme.ui("caret", fallback: Theme.primary)
      storage.beginEditing()
      storage.setAttributes([.font: body, .foregroundColor: ink], range: all)
      defer {
        storage.endEditing()
        view.typingAttributes = [.font: body, .foregroundColor: ink]
      }
      let text = storage.string
      for match in text.matches(of: /(?m)^\s*(?:-\s+)?([\w.%-]+)(?=:)/) {
        storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.property", fallback: Theme.link), range: NSRange(match.1.startIndex..<match.1.endIndex, in: text))
      }
      for match in text.matches(of: /"[^"\n]*"|'[^'\n]*'/) {
        storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.string", fallback: Theme.success), range: NSRange(match.range, in: text))
      }
      for match in text.matches(of: /(?m)^\s*#.*$/) {
        storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.comment", fallback: UIColor(Theme.muted)), range: NSRange(match.range, in: text))
      }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(model) }
  func makeUIView(context: Context) -> UITextView {
    let view = CaretTextView(usingTextLayoutManager: true)
    view.focusOnOpen = model.focusEditorOnOpen
    view.contentInsetAdjustmentBehavior = .never
    view.isEditable = true
    view.backgroundColor = .clear
    view.accessibilityLabel = "YAML definition"
    view.accessibilityIdentifier = "noteEditor"
    view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.autocapitalizationType = .none
    view.autocorrectionType = .no
    view.controls = controls
    view.clipsToBounds = true
    view.text = model.source
    view.delegate = context.coordinator
    let bar = EditorToolbar(controls: controls)
    bar.updateItems()
    view.inputAccessoryView = bar
    controls.editor = view
    controls.finish = { [weak view, model] in
      view?.window?.endEditing(true)
      Task { await model.done() }
    }
    view.selectedRange = NSRange(location: 0, length: 0)
    return view
  }
  func updateUIView(_ view: UITextView, context: Context) {
    let bar = view.inputAccessoryView as? EditorToolbar
    let changed = view.text != model.source
    if changed {
      let selection = view.selectedRange
      view.text = model.source
      view.selectedRange = NSRange(
        location: min(selection.location, view.text.utf16.count), length: 0)
    }
    if changed || context.coordinator.lastSize != size || context.coordinator.appearance != appearance || context.coordinator.lastScheme != scheme {
      context.coordinator.appearance = appearance
      context.coordinator.lastScheme = scheme
      context.coordinator.lastSize = size
      bar?.updateTheme()
      context.coordinator.style(view)
      DispatchQueue.main.async { (view as? CaretTextView)?.revealCaret() }
    }
  }
}
