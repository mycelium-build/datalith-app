import SwiftUI

/// A note in editing (architecture §2.7): its raw source in the code font, tinted by the core's
/// styles, with the core's keyboard bar over the keyboard.
///
/// The text view loads its text once per generation, from the session the core holds for it (its
/// live text, so a view created again after a scene restore, a memory warning or a rotation never
/// starts over from a stale copy), and reports every change back. It starts with the caret where
/// the core put it (a double tap) and, when `anchorY` knows where that tap was, keeps the tapped
/// line where it was on screen. The keyboard's rise and fall are the core's to know: the keyboard
/// bar shows while it is up, the content bar while it is down.
struct NoteEditor: View {
  let start: EditorStart
  /// Where on screen the double tap that opened the editor landed, if one did.
  let anchorY: CGFloat?

  var body: some View {
    // The session of this generation; a newer one means the next DocumentView is on its way.
    if let session = Core.shared.app.editor(), session.generation() == start.generation {
      SourceEditor(start: start, session: session, anchorY: anchorY)
    }
  }
}

struct SourceEditor: UIViewRepresentable {
  let start: EditorStart
  let session: EditorSession
  let anchorY: CGFloat?
  @Environment(\.colorScheme) private var scheme
  @Environment(\.themeRevision) private var appearance
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.keyboardBarInPane) private var barInPane

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    var link: EditorLink?
    var observers: [NSObjectProtocol] = []
    var keyboardVisible: Bool?
    var look: Look?
    let tint = Tint()

    /// What the text view's colours and fonts follow.
    struct Look: Equatable {
      let scheme: ColorScheme
      let appearance: Int
      let size: DynamicTypeSize
    }

    func textViewDidChange(_ view: UITextView) {
      link?.changed()
    }

    func textViewDidChangeSelection(_ view: UITextView) {
      link?.report()
      DispatchQueue.main.async { (view as? CaretTextView)?.revealCaret() }
    }

    /// Return at a caret with no marked text: the core's list rules (continue the item, step out
    /// of an empty nested one, end the list). With no plan the text view inserts its line break.
    func textView(
      _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
    ) -> Bool {
      guard text == "\n", range.length == 0, view.markedTextRange == nil, let link,
        let plan = link.planReturn()
      else { return true }
      link.apply(plan)
      return false
    }

    /// The keyboard rose or fell: the content bar shows only while it is down (the core decides).
    func keyboardChanged(_ visible: Bool) {
      guard visible != keyboardVisible, let link else { return }
      keyboardVisible = visible
      link.session.keyboardChanged(visible: visible)
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIView(context: Context) -> CaretTextView {
    let view = CaretTextView(usingTextLayoutManager: true)
    let text = session.text()
    view.text = text
    let length = UInt32(text.utf16.count)
    let selection = session.selection()
    let from = Int(min(min(selection.start, selection.end), length))
    view.selectedRange = NSRange(
      location: from, length: Int(min(max(selection.start, selection.end), length)) - from)
    view.initialCaretY = anchorY
    view.focusOnOpen = start.focus
    view.contentInsetAdjustmentBehavior = .never
    view.isEditable = true
    view.backgroundColor = .clear
    view.accessibilityLabel = start.label
    view.accessibilityIdentifier = "noteEditor"
    view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    view.alwaysBounceVertical = true
    view.hidesBottomBarEdge()
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.autocapitalizationType = .sentences
    view.clipsToBounds = true
    view.delegate = context.coordinator
    let coordinator = context.coordinator
    let link = EditorLink(session: session, view: view)
    coordinator.link = link
    Core.shared.editor = link
    if !barInPane { view.inputAccessoryView = EditorToolbar() }
    view.textReported = { [weak view, tint = coordinator.tint] text, composing in
      guard let view, !composing else { return }
      tint.request(text, session: session, view: view)
    }
    let rise = NotificationCenter.default.addObserver(
      forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main
    ) { [weak view, weak coordinator] event in
      let frame = event.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect
      MainActor.assumeIsolated {
        guard let view, let coordinator, view.isFirstResponder, let window = view.window,
          let frame
        else { return }
        let local = window.convert(frame, from: window.screen.coordinateSpace)
        coordinator.keyboardChanged(
          window.bounds.intersection(local).height > window.safeAreaInsets.bottom)
      }
    }
    let fall = NotificationCenter.default.addObserver(
      forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main
    ) { [weak coordinator] _ in
      MainActor.assumeIsolated { coordinator?.keyboardChanged(false) }
    }
    coordinator.observers = [rise, fall]
    return view
  }

  func updateUIView(_ view: CaretTextView, context: Context) {
    // A fold to or from tabletop moves the keyboard bar between the keyboard and the shell's pane.
    if barInPane == (view.inputAccessoryView != nil) {
      view.inputAccessoryView = barInPane ? nil : EditorToolbar()
      if view.isFirstResponder { view.reloadInputViews() }
    }
    let look = Coordinator.Look(scheme: scheme, appearance: appearance, size: size)
    guard context.coordinator.look != look else { return }
    context.coordinator.look = look
    context.coordinator.tint.restyle(view, session: session)
    (view.inputAccessoryView as? EditorToolbar)?.themeChanged()
    DispatchQueue.main.async { view.revealCaret() }
  }

  static func dismantleUIView(_ view: CaretTextView, coordinator: Coordinator) {
    // The last input reaches the session before the view goes (a scene torn down, editing left).
    coordinator.link?.report()
    if let link = coordinator.link, Core.shared.editor === link { Core.shared.editor = nil }
    for observer in coordinator.observers { NotificationCenter.default.removeObserver(observer) }
  }
}

/// The syntax tint (`EditorSession.styles`), computed off the main thread for the latest text the
/// session has, and painted when it still matches the text view. Until then, the runs already
/// painted move with the text as it is edited, as attributes of the text storage do.
@MainActor final class Tint {
  private static let queue = DispatchQueue(label: "editor.tint", qos: .userInitiated)
  /// The text to tint next, while a computation runs.
  private var pending: String?
  private var running = false
  private var latest: String?

  func request(_ text: String, session: EditorSession, view: UITextView) {
    latest = text
    guard !running else {
      pending = text
      return
    }
    running = true
    Self.queue.async { [weak self, weak view] in
      let runs = session.styles(text: text)
      DispatchQueue.main.async {
        guard let self else { return }
        self.running = false
        if let view, text == self.latest, view.markedTextRange == nil {
          Self.paint(view, runs: runs)
        }
        if let next = self.pending {
          self.pending = nil
          if let view { self.request(next, session: session, view: view) }
        }
      }
    }
  }

  /// The theme or the text size changed: everything is painted again.
  func restyle(_ view: UITextView, session: EditorSession) {
    view.backgroundColor = Theme.canvasUI
    view.tintColor = Theme.caret
    let base = Self.base(view)
    view.typingAttributes = base
    if view.markedTextRange == nil {
      view.textStorage.setAttributes(
        base, range: NSRange(location: 0, length: view.textStorage.length))
    }
    request(view.text ?? "", session: session, view: view)
  }

  private static func base(_ view: UITextView) -> [NSAttributedString.Key: Any] {
    [
      .font: ThemeFonts.ui(.code, traits: view.traitCollection),
      .foregroundColor: Theme.inkUI,
    ]
  }

  private static func paint(_ view: UITextView, runs: [EditorStyle]) {
    let storage = view.textStorage
    let length = storage.length
    let base = base(view)
    let body = base[.font] as? UIFont ?? .preferredFont(forTextStyle: .body)
    let ink = base[.foregroundColor] as? UIColor ?? .label
    let code = Theme.mutedSurfaceUI
    var faces: [Int: UIFont] = [:]
    storage.beginEditing()
    storage.setAttributes(base, range: NSRange(location: 0, length: length))
    for run in runs {
      let start = min(Int(run.start), length)
      let range = NSRange(location: start, length: min(Int(run.end), length) - start)
      guard range.length > 0 else { continue }
      var attributes: [NSAttributedString.Key: Any] = [.foregroundColor: run.role.color(text: ink)]
      // A heading's run, its marks included, at the theme's heading scale (`EditorStyle.heading`).
      let face = (run.bold ? 1 : 0) | (run.italic ? 2 : 0) | (Int(run.heading) << 2)
      if face != 0 {
        var traits: UIFontDescriptor.SymbolicTraits = []
        if run.bold { traits.insert(.traitBold) }
        if run.italic { traits.insert(.traitItalic) }
        let font = faces[face] ?? {
          let sized = run.heading == 0 ? body : body.withSize(
            body.pointSize * CGFloat(ThemeFonts.headingPercent(Int(run.heading))) / 100)
          return traits.isEmpty ? sized : sized.withTraits(traits)
        }()
        faces[face] = font
        attributes[.font] = font
      }
      if run.code { attributes[.backgroundColor] = code }
      storage.addAttributes(attributes, range: range)
    }
    storage.endEditing()
    view.typingAttributes = base
  }
}

/// The keyboard bar (the core's `KeyboardBarView`), a toolbar over the keyboard as the native app's:
/// the editing keys scroll in a strip, or the suggestions for the wiki link being typed take their
/// place; the last group (✓) stays pinned at the end. In a tabletop posture the shell draws the same
/// bar in the lower pane instead (`PaneKeyboardBar`). Its keys go to the session of the bar's
/// generation, so a key's plan lands in the text view in the same turn.
final class EditorToolbar: UIToolbar {
  private let strip = UIScrollView()
  private let actions = UIToolbar()
  private var shown: KeyboardBarView?
  private var stripWidth: CGFloat = 0
  private var pinnedWidth: CGFloat = 0

  init() {
    super.init(frame: CGRect(x: 0, y: 0, width: 320, height: PaneLayout.barHeight))
    autoresizingMask = [.flexibleWidth]
    strip.showsHorizontalScrollIndicator = false
    strip.addSubview(actions)
    addSubview(strip)
    themeChanged()
    observe()
  }

  required init?(coder: NSCoder) { nil }

  /// Follows the core's keyboard bar: its keys, their state and the suggestions.
  private func observe() {
    withObservationTracking {
      render(Core.shared.store.keyboard)
    } onChange: { [weak self] in
      Task { @MainActor in self?.observe() }
    }
  }

  func themeChanged() {
    Theme.style(self, surface: UIColor(Theme.canvas))
    let appearance = UIToolbarAppearance()
    appearance.configureWithTransparentBackground()
    actions.standardAppearance = appearance
    actions.scrollEdgeAppearance = appearance
    actions.compactAppearance = appearance
    actions.compactScrollEdgeAppearance = appearance
    actions.tintColor = tintColor
    shown = nil
    render(Core.shared.store.keyboard)
  }

  private func render(_ keyboard: KeyboardBarView) {
    guard keyboard != shown else { return }
    shown = keyboard
    accessibilityIdentifier = keyboard.bar.surface.key
    let pinned = keyboard.bar.items.last?.group
    let keys = keyboard.bar.items.filter { $0.group != pinned }.map(barItem)
    let chips = keyboard.suggestions.map { chip($0, generation: keyboard.generation) }
    let done = keyboard.bar.items.filter { $0.group == pinned }.map(barItem)
    items = [.flexibleSpace()] + done
    actions.items = keys + chips
    // UIKit adds spacing outside each item: the strip scrolls past its viewport instead of
    // overflowing under the pinned keys.
    stripWidth = (keys + chips).reduce(32) { $0 + max($1.width, 44) + 24 }
    pinnedWidth = CGFloat(done.count) * 60 + 12
    setNeedsLayout()
  }

  private func barItem(_ item: Item) -> UIBarButtonItem {
    let bar = Theme.barItem(item.icon.assetName, label: item.label, id: item.key) {
      EditorToolbar.run(item.command)
    }
    bar.isEnabled = item.enabled
    bar.isSelected = item.marked
    return bar
  }

  /// A note suggested for the wiki link being typed: its name, the part matching the query in the
  /// accent, and its folder when it is not at the root. A tap puts `[[target]]` in place.
  private func chip(_ suggestion: Suggestion, generation: UInt64) -> UIBarButtonItem {
    var config = UIButton.Configuration.plain()
    config.attributedTitle = Self.title(suggestion)
    config.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8)
    let button = UIButton(configuration: config, primaryAction: UIAction { _ in
      if let link = Core.shared.editor, link.session.generation() == generation {
        link.accept(suggestion.target)
      }
    })
    button.accessibilityIdentifier = "suggestion." + suggestion.key
    button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    let item = UIBarButtonItem(customView: button)
    item.width = ceil(button.intrinsicContentSize.width)
    if #available(iOS 26, *) { item.hidesSharedBackground = true }
    return item
  }

  private static func title(_ suggestion: Suggestion) -> AttributedString {
    let font = UIFont.preferredFont(
      forTextStyle: .body, compatibleWith: UITraitCollection(preferredContentSizeCategory: .large))
    var name = AttributedString(suggestion.label)
    name.font = font
    name.foregroundColor = Theme.ink
    let label = suggestion.label as NSString
    if let highlight = suggestion.highlight {
      let start = min(Int(highlight.start), label.length)
      let end = min(max(Int(highlight.end), start), label.length)
      if let range = Range(NSRange(location: start, length: end - start), in: suggestion.label),
        let indices = Range(range, in: name)
      {
        name[indices].foregroundColor = Theme.accent
        name[indices].font = font.withTraits(.traitBold)
      }
    }
    if let detail = suggestion.detail {
      var folder = AttributedString("  " + detail)
      folder.font = UIFont.preferredFont(
        forTextStyle: .caption1, compatibleWith: UITraitCollection(preferredContentSizeCategory: .large))
      folder.foregroundColor = Theme.muted
      name += folder
    }
    return name
  }

  /// A key of the bar: to the session of the bar's generation, through the text view's link when
  /// it shows that session; with no view for it, ✓ still leaves editing.
  static func run(_ id: CommandId) {
    let keyboard = Core.shared.store.keyboard
    if let link = Core.shared.editor, link.session.generation() == keyboard.generation {
      link.command(id)
    } else if let session = Core.shared.app.editor(), session.generation() == keyboard.generation {
      _ = session.command(id: id)
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let inset = safeAreaInsets
    strip.frame = CGRect(
      x: inset.left, y: 0, width: max(0, bounds.width - inset.left - inset.right - pinnedWidth),
      height: bounds.height)
    actions.frame = CGRect(x: 0, y: 0, width: stripWidth, height: bounds.height)
    strip.contentSize = actions.bounds.size
    bringSubviewToFront(strip)
  }
}

/// The keyboard bar drawn by the shell in the lower pane of a tabletop posture, right above the
/// keyboard, while the editor shows no bar of its own (`\.keyboardBarInPane`).
struct PaneKeyboardBar: UIViewRepresentable {
  @Environment(\.themeRevision) private var revision

  final class Coordinator {
    var revision: Int?
  }

  func makeCoordinator() -> Coordinator { Coordinator() }
  func makeUIView(context: Context) -> EditorToolbar { EditorToolbar() }
  func updateUIView(_ bar: EditorToolbar, context: Context) {
    // Only a new theme repaints it: its items follow the core by themselves.
    guard context.coordinator.revision != revision else { return }
    context.coordinator.revision = revision
    bar.themeChanged()
  }
}

extension EnvironmentValues {
  /// The shell draws the keyboard bar in its own pane (a tabletop posture): the note editor puts
  /// none over the keyboard.
  @Entry var keyboardBarInPane = false
}

extension NSRange {
  var core: TextRange {
    TextRange(start: UInt32(location), end: UInt32(location + length))
  }
}

extension TextRange {
  var range: NSRange {
    let from = Int(min(start, end))
    return NSRange(location: from, length: Int(max(start, end)) - from)
  }
}

/// One note in editing: the session of its generation and the text view that shows it. Every
/// report and every command for this widget goes through it.
@MainActor final class EditorLink {
  let session: EditorSession
  private(set) weak var view: CaretTextView?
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
  init(session: EditorSession, view: CaretTextView) {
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

/// The note's text view. ⌘B, ⌘I and ⌘K (the catalog's shortcuts of the keyboard bar's keys) and the
/// system's Bold and Italic are the core's commands; ⌘E and Escape are ✓. ⌘Z and ⇧⌘Z are the
/// text view's own undo manager.
final class CaretTextView: UITextView, DocumentShortcutSource {
  weak var link: EditorLink?
  /// Where on screen the line of the caret goes when the view first lays out (a double tap in
  /// reading keeps the tapped line where it was).
  var initialCaretY: CGFloat?
  var focusOnOpen = false
  /// A text the view showed has reached the session: `text` (and whether it was `composing`).
  var textReported: (String, _ composing: Bool) -> Void = { _, _ in }
  private var lastViewport = CGSize.zero

  /// The editor's keys, from the core's table (`Editor` scope). Undo and Redo are the undo
  /// manager's own ⌘Z and ⇧⌘Z (capability `EditorUndo`).
  private static let shortcuts: [Shortcut] = Keys.scope(.editor).filter {
    $0.command != .editorUndo && $0.command != .editorRedo
  }

  override var keyCommands: [UIKeyCommand]? {
    guard link != nil else { return nil }
    return Self.shortcuts.enumerated().map { index, shortcut in
      let command = UIKeyCommand(
        action: #selector(runShortcut(_:)), input: shortcut.input,
        modifierFlags: shortcut.flags, propertyList: index)
      command.discoverabilityTitle = shortcut.label
      command.wantsPriorityOverSystemBehavior = true
      return command
    }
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
    guard let index = sender.propertyList as? Int, Self.shortcuts.indices.contains(index),
      let command = Self.shortcuts[index].command
    else { return }
    link?.command(command)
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
