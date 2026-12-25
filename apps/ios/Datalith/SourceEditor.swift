import SwiftUI

extension NSRange {
  init?(sourceStart: UInt32, sourceEnd: UInt32, limit: Int) {
    guard sourceStart <= sourceEnd, Int(sourceEnd) <= limit else { return nil }
    self.init(location: Int(sourceStart), length: Int(sourceEnd - sourceStart))
  }
}

extension UITextInput {
  // UIKit inserts a prediction as marked text ahead of the caret, then replaces
  // it with a normal edit on acceptance. Keep composition edits from other IMEs.
  func showsPrediction(in text: String, over saved: String) -> Bool {
    predictionRange(in: text, over: saved) != nil
  }

  fileprivate func predictionRange(in text: String, over saved: String) -> NSRange? {
    guard let marked = markedTextRange, !marked.isEmpty,
      let selection = selectedTextRange, selection.isEmpty,
      compare(selection.start, to: marked.start) == .orderedSame
    else { return nil }
    let range = NSRange(
      location: offset(from: beginningOfDocument, to: marked.start),
      length: offset(from: marked.start, to: marked.end))
    guard let part = Range(range, in: text),
      text.replacingCharacters(in: part, with: "").utf8.elementsEqual(saved.utf8)
    else { return nil }
    return range
  }
}

private final class EditingView: UITextView, UIGestureRecognizerDelegate {
  private lazy var history = EditorHistory(self)
  override var undoManager: UndoManager? { returnKeyType == .next ? super.undoManager : history }

  override var keyCommands: [UIKeyCommand]? {
    guard isEditable, returnKeyType != .next else { return super.keyCommands }
    let undo = UIKeyCommand(input: "z", modifierFlags: .command, action: #selector(undoEdit))
    let redo = UIKeyCommand(input: "z", modifierFlags: [.command, .shift], action: #selector(redoEdit))
    undo.wantsPriorityOverSystemBehavior = true
    redo.wantsPriorityOverSystemBehavior = true
    return [undo, redo] + (super.keyCommands ?? [])
  }

  @objc private func undoEdit() { history.undo() }
  @objc private func redoEdit() { history.redo() }

  private var keyboardHeight: CGFloat = 0
  private var panelWidth: CGFloat = 0
  private var originalKeyboard: (size: CGSize, height: CGFloat)?
  private var measuringKeyboard = false
  private var restorePanel: Task<Void, Never>?
  private weak var panelTap: UITapGestureRecognizer?

  func trackKeyboard() {
    NotificationCenter.default.addObserver(
      self, selector: #selector(frameChanged), name: UIResponder.keyboardDidChangeFrameNotification,
      object: nil)
    let tap = UITapGestureRecognizer(target: self, action: #selector(showKeyboard))
    tap.cancelsTouchesInView = false
    tap.isEnabled = false
    panelTap = tap
    tap.delegate = self
    addGestureRecognizer(tap)
  }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
  ) -> Bool { true }

  @objc private func frameChanged(_ notification: Notification) {
    guard isFirstResponder, inputView == nil,
      let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
      let accessory = inputAccessoryView, frame.height > 0 else { return }
    let height = frame.height - accessory.bounds.height
    if measuringKeyboard {
      guard let window, frame.width == window.bounds.width, height > Tokens.rowIos else { return }
      // A rotating phone can report the new width but the old bottom edge.
      // iPad keyboards can float or split and need not reach the screen edge.
      if traitCollection.userInterfaceIdiom == .phone {
        guard let screen = window.windowScene?.screen, frame.width == screen.bounds.width,
          abs(frame.maxY - screen.bounds.maxY) <= 1 / screen.scale else { return }
      }
      // UIKit reports the old panel, then the keys, then the accessory and
      // predictions. Restore only after the last of those frames settles.
      restorePanel?.cancel()
      let delay = height == keyboardHeight ? 450 : 100
      restorePanel = Task { [weak self] in
        try? await Task.sleep(for: .milliseconds(delay))
        guard !Task.isCancelled, let self, measuringKeyboard, isFirstResponder,
          let coordinator = delegate as? SourceEditor.Coordinator else { return }
        // The last notification can describe the keys alone. The attached
        // toolbar’s lower edge separates them from the accessory itself.
        self.keyboardHeight = height
        if traitCollection.userInterfaceIdiom == .phone, let screen = window.windowScene?.screen,
          accessory.window != nil {
          let bottom = accessory.convert(accessory.bounds, to: screen.coordinateSpace).maxY
          let measured = screen.bounds.maxY - bottom
          if bottom > 0, measured > Tokens.rowIos { self.keyboardHeight = measured }
        }
        if let original = self.originalKeyboard, original.size == window.bounds.size {
          self.keyboardHeight = original.height
        }
        UIView.performWithoutAnimation { self.showPanel(coordinator) }
        coordinator.update(self)
      }
    } else {
      keyboardHeight = height
    }
  }

  private func resizePanelIfNeeded() {
    guard isFirstResponder, inputView is FormatPanel, let width = window?.bounds.width,
      width > 0, width != panelWidth, keyboardHeight > Tokens.rowIos else { return }
    panelWidth = width
    let measure = { [weak self] in
      guard let self, isFirstResponder, inputView is FormatPanel,
        window?.bounds.width == width else { return }
      // A fold or rotation changes the system keyboard independently of the editor width.
      measuringKeyboard = true
      UIView.performWithoutAnimation {
        self.inputView = nil
        self.reloadInputViews()
      }
    }
    if let transition = window?.rootViewController?.transitionCoordinator,
      transition.animate(alongsideTransition: nil, completion: { _ in measure() }) { return }
    DispatchQueue.main.async(execute: measure)
  }

  @objc func showKeyboard() {
    guard inputView != nil || measuringKeyboard else { return }
    restorePanel?.cancel()
    measuringKeyboard = false
    panelTap?.isEnabled = false
    inputView = nil
    reloadInputViews()
    (delegate as? SourceEditor.Coordinator)?.update(self)
  }

  func showPanel(_ coordinator: SourceEditor.Coordinator) {
    if !measuringKeyboard {
      originalKeyboard = nil
      if let window, traitCollection.userInterfaceIdiom == .phone,
        let screen = window.windowScene?.screen, let accessory = inputAccessoryView, accessory.window != nil {
        let bottom = accessory.convert(accessory.bounds, to: screen.coordinateSpace).maxY
        let actual = screen.bounds.maxY - bottom
        if bottom > 0, actual > Tokens.rowIos {
          originalKeyboard = (window.bounds.size, actual)
        }
      }
    }
    let height = keyboardHeight > Tokens.rowIos ? keyboardHeight : Tokens.rowIos * CGFloat(PanelKey.rows.count)
    measuringKeyboard = false
    panelWidth = window?.bounds.width ?? 0
    panelTap?.isEnabled = true
    inputView = FormatPanel(height: height) { [weak self, weak coordinator] key in
      if let self { coordinator?.performPanel(key, in: self) }
    }
    coordinator.stylePanel(self)
    reloadInputViews()
  }

  private var divided = false
  private var lastHeight: CGFloat = 0
  var pendingFocus = false

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard pendingFocus, window != nil else { return }
    pendingFocus = false
    if isEditable && findInteraction?.isFindNavigatorVisible != true { becomeFirstResponder() }
  }

  func revealCaret() {
    guard isFirstResponder, let selection = selectedTextRange else { return }
    let rect = caretRect(for: selection.end)
    scrollRectToVisible(rect.insetBy(dx: 0, dy: -rect.height), animated: false)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    resizePanelIfNeeded()
    let height = bounds.height - adjustedContentInset.top - adjustedContentInset.bottom
    let bottom =
      contentSize.height - textContainerInset.bottom > height
      ? max(height * 0.45, Tokens.rowIos + (font?.lineHeight ?? 0)) : Tokens.space2
    if textContainerInset.bottom != bottom { textContainerInset.bottom = bottom }
    if height < lastHeight { DispatchQueue.main.async { [weak self] in self?.revealCaret() } }
    lastHeight = height
    guard #available(iOS 27.1, *) else { return }
    // Tracking the division invalidates layout when the keyboard moves to the other panel.
    let nowDivided = !reservedRegions(kind: .division).isEmpty
    guard divided != nowDivided else { return }
    divided = nowDivided
    DispatchQueue.main.async { [weak self] in
      guard let self, isFirstResponder, let selection = selectedTextRange else { return }
      scrollRectToVisible(caretRect(for: selection.end), animated: false)
    }
  }
}

struct SourceEditor: UIViewRepresentable {
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.isEnabled) var enabled
  @Environment(\.horizontalSizeClass) private var sizeClass
  @ScaledMetric(relativeTo: .body) private var bodyPoints: CGFloat = 17
  let document: Autosave
  let note: Bool
  var catalog: MobileCatalog?
  var path = ""

  var vault: Vault?

  func makeCoordinator() -> Coordinator {
    let coordinator = Coordinator(document, note: note)
    coordinator.vault = vault
    return coordinator
  }

  func makeUIView(context: Context) -> UITextView {
    makeTextView(coordinator: context.coordinator)
  }

  func makeTextView(coordinator: Coordinator) -> UITextView {
    let view = EditingView(usingTextLayoutManager: true)
    if note { view.trackKeyboard() }
    document.editor = view
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.smartInsertDeleteType = .no
    let title = vault?.newTitle
    view.text = title ?? document.value
    if title != nil { view.returnKeyType = .next }
    view.isFindInteractionEnabled = true
    view.backgroundColor = .clear
    view.alwaysBounceVertical = true
    view.selectedRange = title.map { NSRange(location: 0, length: $0.utf16.count) } ?? document.selection
    view.delegate = coordinator
    if title == nil { view.inputAccessoryView = coordinator.toolbar }
    coordinator.toolbar.sizeToFit()
    return view
  }

  func updateUIView(_ view: UITextView, context: Context) {
    if view.isEditable != enabled { view.isEditable = enabled }
    let face = note ? fonts.reading : fonts.code
    let coordinator = context.coordinator
    let font =
      UIFont(name: face.postScriptName(bold: false), size: bodyPoints)
      ?? .preferredFont(forTextStyle: .body)
    let ink = UIColor(Color(rgba: colors.text))
    let accent = UIColor(Color(rgba: colors.accent))
    let muted = UIColor(Color(rgba: colors.textMuted))
    let settings = "\(fonts.title.rawValue)\(fonts.serifHeadings)\(fonts.code.rawValue)"
    if coordinator.baseFont != font || coordinator.colors != colors || coordinator.ink != ink
      || coordinator.styleSettings != settings || coordinator.catalog !== catalog
      || coordinator.styleWidth != view.bounds.width
    {
      coordinator.styledSource = nil
      coordinator.styleSettings = settings
      coordinator.styleWidth = view.bounds.width
      coordinator.baseFont = font
      coordinator.ink = ink
      coordinator.muted = muted
      coordinator.accent = accent
      coordinator.fonts = fonts
      coordinator.points = bodyPoints
      if view.font == nil || !note || vault?.newTitle != nil {
        view.font = font
        view.textColor = ink
      }
    }
    view.tintColor = accent
    coordinator.path = path
    coordinator.catalog = catalog
    coordinator.toolbar.tintColor = ink
    if coordinator.colors != colors || coordinator.toolbar.standardAppearance.backgroundColor == nil {
      let bar = UIToolbarAppearance()
      bar.configureWithOpaqueBackground()
      bar.backgroundColor = UIColor(Color(rgba: colors.surfaceBar))
      bar.shadowColor = UIColor(Color(rgba: colors.hairline))
      coordinator.toolbar.standardAppearance = bar
      coordinator.toolbar.scrollEdgeAppearance = bar
    }
    coordinator.colors = colors
    coordinator.stylePanel(view)
    if let title = vault?.newTitle {
      view.font = Heading.fittedFont(
        fonts, serif: fonts.serifTitle, scale: view.traitCollection.displayScale, bodyPoints: bodyPoints,
        chunks: Heading.words(AttributedString(title)), width: view.bounds.width)
      view.accessibilityLabel = text(key: .title)
    } else {
      coordinator.showBody(view)
      coordinator.restyle(view)
      coordinator.update(view)
    }
    if enabled && coordinator.sizeClass != sizeClass {
      coordinator.sizeClass = sizeClass
      // Collapsing the split view can resign the editor during the transition.
      DispatchQueue.main.async {
        guard view.isEditable, view.findInteraction?.isFindNavigatorVisible != true else { return }
        guard view.window != nil else {
          (view as? EditingView)?.pendingFocus = true
          return
        }
        view.becomeFirstResponder()
        if document.entryAnchor == nil { view.scrollRangeToVisible(view.selectedRange) }
      }
    }
  }

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    weak var vault: Vault?
    let toolbar = UIToolbar()
    private var formatIcon: UIImage?
    var colors = palette(dark: false)

    func stylePanel(_ view: UITextView) {
      (view.inputView as? FormatPanel)?.configure(
        colors: colors, face: fonts?.interface ?? .plex, points: max(points, UIFont.labelFontSize))
    }

    func showBody(_ view: UITextView) {
      guard view.returnKeyType == .next else { return }
      applying = true
      view.returnKeyType = .default
      view.accessibilityLabel = nil
      // The title and body share a first responder. Replace the keyboard's
      // sentence context without dropping any in-flight key events.
      view.inputDelegate?.textWillChange(view)
      view.text = document.value
      view.font = baseFont
      view.selectedRange = NSRange(location: 0, length: 0)
      view.autocapitalizationType = .sentences
      view.inputDelegate?.textDidChange(view)
      view.undoManager?.removeAllActions()
      view.inputAccessoryView = toolbar
      view.reloadInputViews()
      applying = false
    }
    let note: Bool
    let document: Autosave
    var sizeClass: UserInterfaceSizeClass?
    private var commands: [TextKey] = []
    private var buttons: [TextKey: UIButton] = [:]
    private var contextTask: Task<Void, Never>?
    private var applying = false
    var catalog: MobileCatalog?
    var path = ""
    var accent = UIColor.tintColor

    init(_ document: Autosave, note: Bool) {
      self.note = note
      self.document = document
    }

    var styleTask: Task<Void, Never>?
    var styledSource: String?
    var baseFont: UIFont?
    var ink: UIColor?
    var styleWidth: CGFloat = 0
    var styleSettings = ""
    var fonts: Typography?
    var points: CGFloat = 0
    var muted: UIColor?
    var blocks: [NoteBlock] = []

    func restyle(_ view: UITextView) {
      let source = view.text ?? ""
      guard let fonts, let baseFont, let ink, let muted,
        view.markedTextRange == nil, styledSource?.utf8.elementsEqual(source.utf8) != true
      else { return }
      styleTask?.cancel()
      styledSource = source
      if !note {
        let storage = view.textStorage
        storage.beginEditing()
        storage.addAttribute(
          .foregroundColor, value: ink, range: NSRange(location: 0, length: storage.length))
        Self.colorYAML(storage, frontMatter: false, key: accent, muted: muted)
        storage.endEditing()
        return
      }
      guard let catalog else {
        styledSource = nil
        return
      }
      styleTask = Task { [weak self, weak view, path] in
        let model = await Task.detached { catalog.reader(current: path, source: source) }.value
        guard !Task.isCancelled, let self, let view, document.editor === view,
          source.utf8.elementsEqual(view.text.utf8)
        else { return }
        guard view.markedTextRange == nil else {
          styledSource = nil
          return
        }
        blocks = model.blocks
        let storage = view.textStorage
        let code =
          UIFont(name: fonts.code.postScriptName(bold: false), size: points * 15 / 17) ?? baseFont
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineSpacing = Tokens.space1
        storage.beginEditing()
        storage.addAttributes(
          [.font: baseFont, .foregroundColor: ink, .paragraphStyle: paragraph],
          range: NSRange(location: 0, length: storage.length))
        for block in blocks {
          guard let range = NSRange(
            sourceStart: block.sourceStart, sourceEnd: block.sourceEnd, limit: storage.length)
          else { continue }
          var face = baseFont
          var inlineCode = code
          let spans: [NoteSpan]
          switch block.content {
          case .heading(let level, let parts):
            inlineCode = code.withSize(points)
            face = Heading.fittedFont(
              fonts, serif: fonts.serifHeadings, scale: view.traitCollection.displayScale,
              bodyPoints: points,
              chunks: Heading.words(AttributedString(parts.map(\.value).joined())),
              width: view.bounds.width - 2 * view.textContainer.lineFragmentPadding, level: level)
            spans = parts
          case .paragraph(let parts): spans = parts
          case .code:
            storage.addAttribute(.font, value: code, range: range)
            continue
          case .table(let headers, let rows): spans = (headers + rows.flatMap { $0 }).flatMap { $0 }
          case .quote, .items, .item, .rule:
            storage.addAttribute(.foregroundColor, value: muted, range: range)
            continue
          }
          storage.addAttributes([.font: face, .foregroundColor: muted], range: range)
          for span in spans {
            guard let inner = NSRange(
              sourceStart: span.sourceStart, sourceEnd: span.sourceEnd, limit: storage.length)
            else { continue }
            var run = span.styles.contains(.code) ? inlineCode : face
            var traits = run.fontDescriptor.symbolicTraits
            if span.styles.contains(.strong) { traits.insert(.traitBold) }
            if span.styles.contains(.emphasis) { traits.insert(.traitItalic) }
            if let descriptor = run.fontDescriptor.withSymbolicTraits(traits) {
              run = UIFont(descriptor: descriptor, size: run.pointSize)
            }
            storage.addAttributes(
              [.font: run, .foregroundColor: span.link == nil ? ink : UIColor(Color(rgba: colors.textLink))], range: inner)
          }
        }
        Self.colorYAML(storage, frontMatter: true, key: accent, muted: muted)
        storage.endEditing()
        view.layoutIfNeeded()
        if let anchor = document.entryAnchor, view.window != nil {
          Self.align(view, anchor: anchor)
          document.entryAnchor = nil
        }
      }
    }

    static func colorYAML(_ storage: NSTextStorage, frontMatter: Bool, key: UIColor, muted: UIColor)
    {
      let text = storage.string as NSString
      var cursor = 0
      if frontMatter {
        guard text.hasPrefix("---"), text.length > 3 else { return }
        let opening = text.lineRange(for: NSRange(location: 0, length: 0))
        guard text.substring(with: opening).trimmingCharacters(in: .whitespacesAndNewlines) == "---"
        else { return }
        cursor = NSMaxRange(opening)
        storage.addAttribute(.foregroundColor, value: muted, range: opening)
      }
      while cursor < text.length {
        let line = text.lineRange(for: NSRange(location: cursor, length: 0))
        cursor = NSMaxRange(line)
        let content = text.substring(with: line).trimmingCharacters(in: .whitespacesAndNewlines)
        let end = frontMatter && (content == "---" || content == "...")
        if end || content.hasPrefix("#") {
          storage.addAttribute(.foregroundColor, value: muted, range: line)
          if end { break }
        } else if let colon = content.firstIndex(of: ":"),
          content[content.index(after: colon)...].first?.isWhitespace != false
        {
          let token = text.range(of: String(content[...colon]), options: .literal, range: line)
          if token.location != NSNotFound {
            storage.addAttribute(.foregroundColor, value: key, range: token)
          }
        }
      }
    }

    static func align(_ view: UITextView, anchor: NoteAnchor) {
      guard let pos = view.position(from: view.beginningOfDocument, offset: anchor.offset) else {
        return
      }
      if let layout = view.textLayoutManager { layout.ensureLayout(for: layout.documentRange) }
      let rect = view.caretRect(for: pos)
      let delta = view.convert(rect, to: nil).minY - anchor.y
      let target = view.contentOffset.y + delta
      if target < -view.adjustedContentInset.top {
        view.textContainerInset.top += -view.adjustedContentInset.top - target
        view.layoutIfNeeded()
      }
      view.setContentOffset(
        CGPoint(x: 0, y: max(-view.adjustedContentInset.top, target)), animated: false)
    }

    func readingAnchor(_ view: UITextView) -> NoteAnchor? {
      guard let selection = view.selectedTextRange else { return nil }
      var index = view.selectedRange.location
      let visible = view.bounds.inset(by: view.adjustedContentInset)
      if !visible.intersects(view.caretRect(for: selection.start)),
        let first = view.closestPosition(to: CGPoint(x: visible.minX, y: visible.minY))
      {
        index = view.offset(from: view.beginningOfDocument, to: first)
      }
      let start = blocks.last(where: { $0.sourceStart <= index })?.sourceStart ?? 0
      guard let pos = view.position(from: view.beginningOfDocument, offset: Int(start)) else {
        return nil
      }
      return NoteAnchor(offset: Int(start), y: view.convert(view.caretRect(for: pos), to: nil).minY)
    }

    func textViewDidChange(_ view: UITextView) {
      guard !applying, !settling, !view.showsPrediction(in: view.text, over: vault?.newTitle ?? document.value) else { return }
      if view.returnKeyType == .next {
        vault?.newTitle = view.text
        return
      }
      (view.undoManager as? EditorHistory)?.record(
        from: document.value, to: view.text, before: document.selection, after: view.selectedRange,
        command: false)
      document.selection = view.selectedRange
      document.edit(view.text)
      restyle(view)
      (view as? EditingView)?.revealCaret()
      update(view)
    }

    func textViewDidChangeSelection(_ view: UITextView) {
      guard !applying, !settling, view.returnKeyType != .next else { return }
      // UIKit can move the selection before delivering the corresponding text change.
      if view.markedTextRange == nil, view.textStorage.length == document.value.utf16.count,
        view.text.utf8.elementsEqual(document.value.utf8) {
        document.selection = view.selectedRange
        (view.undoManager as? EditorHistory)?.moveSelection(to: view.selectedRange)
      }
      restyle(view)
      update(view)
    }

    func textViewDidEndEditing(_ view: UITextView) {
      contextTask?.cancel()
      document.suggestions = []
    }

    func textViewDidBeginEditing(_ view: UITextView) {
      update(view)
    }

    func textView(
      _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
    ) -> Bool {
      if view.returnKeyType == .next, let vault {
        if text == "\n" {
          vault.submitTitle()
          if vault.newTitle == nil { showBody(view) }
          return false
        }
        return !text.contains(where: \.isNewline)
      }
      if !applying, !settling {
        (view.undoManager as? EditorHistory)?.pendingSelection = view.selectedRange
      }
      guard note, !applying, text == "\n", range.length == 0,
        range == view.selectedRange, settleInput(view), range == view.selectedRange,
        let change = continueList(source: view.text, cursor: UInt32(range.location))
      else { return true }
      apply(change, in: view)
      return false
    }

    func apply(_ change: EditorChange, in view: UITextView) {
      guard view.isEditable, view.markedTextRange == nil, document.editor === view else { return }
      let before = view.selectedRange
      let source = view.text ?? ""
      let history = view.undoManager as? EditorHistory
      if !source.utf8.elementsEqual(document.value.utf8) { history?.reset() }
      let old = EditorHistory.difference(source, change.source)
      let after = change.source as NSString
      let replacement = after.substring(with: NSRange(
        location: old.location, length: old.length + after.length - view.textStorage.length))
      applying = true
      view.selectedRange = old
      if replacement.isEmpty {
        if old.length > 0 { view.deleteBackward() }
      } else {
        view.insertText(replacement)
      }
      view.selectedRange = NSRange(
        location: Int(change.start), length: Int(change.end - change.start))
      applying = false
      history?.record(from: source, to: view.text, before: before, after: view.selectedRange, command: true)
      finishChange(view)
    }

    func replay(in view: UITextView, range: NSRange, text: String, selection: NSRange) {
      applying = true
      view.inputDelegate?.textWillChange(view)
      view.textStorage.replaceCharacters(in: range, with: text)
      view.selectedRange = selection
      view.inputDelegate?.textDidChange(view)
      applying = false
      finishChange(view)
    }

    private func finishChange(_ view: UITextView) {
      document.selection = view.selectedRange
      if !document.value.utf8.elementsEqual(view.text.utf8) { document.edit(view.text) }
      restyle(view)
      (view as? EditingView)?.revealCaret()
      update(view)
    }

    func update(_ view: UITextView) {
      guard !applying, view.returnKeyType != .next else { return }
      contextTask?.cancel()
      let range = view.selectedRange
      guard range.location != NSNotFound else { return }
      let source = view.text ?? ""
      let start = UInt32(range.location)
      let end = UInt32(NSMaxRange(range))
      if commands.isEmpty { configure(view, inList: false) }
      contextTask = Task { [weak self, weak view, catalog, path, note] in
        let result = await Task.detached {
          let styles = activeStyles(source: source, start: start, end: end)
          let active = note ? activeNoteActions(source: source, start: start, end: end) : []
          let inList = styles.list || active.contains(.task) || active.contains(.number) || active.contains(.bullet)
          let indentation = inList ? listIndentation(source: source, start: start, end: end) : nil
          let links =
            note && start == end
            ? catalog?.linkSuggestions(current: path, source: source, cursor: start) : nil
          return (styles, indentation, links ?? [], active, inList)
        }.value
        guard !Task.isCancelled, let self, let view, document.editor === view,
          range == view.selectedRange, source.utf8.elementsEqual(view.text.utf8)
        else { return }
        let (styles, indentation, links, active, inList) = result
        configure(view, inList: inList)
        let panel = view.inputView as? FormatPanel
        @MainActor func highlight(_ button: UIButton, selected: Bool) {
          button.isSelected = selected
          button.tintColor = selected ? accent : toolbar.tintColor
          button.setTitleColor(button.tintColor, for: .normal)
          button.alpha = button.isEnabled ? 1 : Tokens.opacityDisabled
        }
        @MainActor func reflect(_ command: TextKey, on button: UIButton) {
          switch command {
          case .undo: button.isEnabled = view.undoManager?.canUndo == true
          case .redo: button.isEnabled = view.undoManager?.canRedo == true
          case .indent: button.isEnabled = !note || indentation?.canIndent == true
          case .outdent: button.isEnabled = !note || indentation?.canOutdent == true
          case .bold: button.isSelected = styles.bold
          case .italic: button.isSelected = styles.italic
          case .heading: button.isSelected = styles.heading
          case .addTask: button.isSelected = styles.task || active.contains(.task)
          case .format:
            button.isSelected = panel != nil
            button.accessibilityLabel = text(key: panel == nil ? .format : .showKeyboard)
            button.setImage(panel == nil ? formatIcon : Pixel("shortcuts").artworkImage, for: .normal)
          case .link: button.isSelected = styles.link
          default: break
          }
          highlight(button, selected: button.isSelected)
        }
        for (command, button) in buttons { reflect(command, on: button) }
        if let panel {
          for (key, button) in panel.keys {
            switch key {
            case .command(let command): reflect(command, on: button)
            case .style(let action): highlight(button, selected: active.contains(action))
            }
          }
        }
        let shown = view.isFirstResponder && view.markedTextRange == nil ? links : []
        if document.suggestions != shown { document.suggestions = shown }
      }
    }

    func accept(_ item: LinkSuggestion, in view: UITextView) {
      guard let catalog, settleInput(view), view.selectedRange.length == 0 else { return }
      let source = view.text ?? ""
      let range = view.selectedRange
      Task { [path] in
        let change = await Task.detached {
          catalog.acceptLink(
            current: path, source: source, cursor: UInt32(range.location), path: item.path)
        }.value
        guard let change, range == view.selectedRange, view.isFirstResponder,
          source.utf8.elementsEqual(view.text.utf8)
        else { return }
        apply(change, in: view)
      }
    }

    private func configure(_ view: UITextView, inList: Bool) {
      var keys: [TextKey] = [.undo, .redo]
      if note {
        keys += [.bold, .italic, .link]
        keys += inList ? [.indent, .outdent, .addTask] : [.heading, .addTask]
      } else {
        keys += [.indent, .outdent, .colon, .dash]
      }
      keys.append(.findInNote)
      guard commands != keys else { return }
      commands = keys
      buttons = [:]
      let row = KeyRow()
      row.distribution = .fillEqually
      for command in commands + (note ? [.format] : []) {
        let button = ToolbarKey(
          type: .custom,
          primaryAction: UIAction { [weak self, weak view] _ in
            if let view, view.isEditable {
              self?.perform(command, in: view)
            }
          })
        button.isAccessibilityElement = true
        button.accessibilityLabel = text(key: command)
        switch command {
        case .colon, .dash:
          button.setTitle(command == .colon ? ":" : "-", for: .normal)
        case .format:
          let face = fonts?.interface ?? .plex
          let font = UIFont(name: face.postScriptName(bold: true), size: UIFont.labelFontSize) ?? .preferredFont(forTextStyle: .body)
          let label = NSAttributedString(string: "Aa", attributes: [.font: font])
          formatIcon = UIGraphicsImageRenderer(size: label.size()).image { _ in
            label.draw(at: .zero)
          }.withRenderingMode(.alwaysTemplate)
          button.setImage(formatIcon, for: .normal)
        case .bold, .italic, .heading:
          PanelKey.command(command).label(button, face: fonts?.interface ?? .plex, size: UIFont.labelFontSize)
        case .indent, .outdent:
          button.setImage(FormatKey.indent(out: command == .outdent), for: .normal)
        case .redo:
          button.setImage(
            Pixel("undo").artworkImage.withHorizontallyFlippedOrientation(), for: .normal)
        default: button.setImage(Pixel(Self.icon(command)).artworkImage, for: .normal)
        }
        buttons[command] = button
        if command != .format { row.addArrangedSubview(button) }
        button.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
      }
      let item = UIBarButtonItem(customView: row)
      item.hidesSharedBackground = true
      item.isPaddingRemoved = true
      if let button = buttons[.format] {
        row.formatKey = button
        row.addSubview(button)
      }
      toolbar.items = [.flexibleSpace(), item, .flexibleSpace()]
    }

    static func icon(_ key: TextKey) -> String {
      switch key {
      case .undo, .redo: return "undo"
      case .link: return "link"
      case .addTask: return "todo"
      default: return "search"
      }
    }

    private var settling = false

    func settleInput(_ view: UITextView) -> Bool {
      guard view.markedTextRange != nil else { return true }
      let saved = vault?.newTitle ?? document.value
      let visible = view.text ?? ""
      let prediction = view.predictionRange(in: visible, over: saved)
      settling = true
      // Let the keyboard end its replacement session before changing the caret.
      // UIKit can commit a prediction here. Remove only that exact suffix.
      view.inputDelegate?.selectionWillChange(view)
      view.unmarkText()
      if let range = prediction, visible.utf8.elementsEqual(view.text.utf8) {
        view.textStorage.deleteCharacters(in: range)
        view.selectedRange = NSRange(location: range.location, length: 0)
      }
      view.inputDelegate?.selectionDidChange(view)
      settling = false
      if !saved.utf8.elementsEqual(view.text.utf8) { textViewDidChange(view) }
      return view.markedTextRange == nil
    }

    func performPanel(_ key: PanelKey, in view: UITextView) {
      guard view.isEditable, settleInput(view) else { return }
      switch key {
      case .command(let command): perform(command, in: view)
      case .style(let action):
        let range = view.selectedRange
        guard Range(range, in: view.text) != nil,
          let change = applyNoteAction(
            source: view.text, start: UInt32(range.location), end: UInt32(NSMaxRange(range)),
            action: action)
        else { return }
        apply(change, in: view)
      }
    }

    private func moveCaret(_ key: TextKey, in view: UITextView) {
      guard let selection = view.selectedTextRange else { return }
      let forward = key == .nextWord || key == .lineEnd
      let origin = forward ? selection.end : selection.start
      let target: UITextPosition?
      if key == .lineStart || key == .lineEnd {
        var start = 0
        var end = 0
        (view.text as NSString).getLineStart(
          &start, end: nil, contentsEnd: &end,
          for: NSRange(location: view.offset(from: view.beginningOfDocument, to: origin), length: 0))
        target = view.position(from: view.beginningOfDocument, offset: forward ? end : start)
      } else {
        let direction = UITextDirection(rawValue: (forward ? UITextStorageDirection.forward : .backward).rawValue)
        var position = origin
        while !view.tokenizer.isPosition(position, withinTextUnit: .word, inDirection: direction) {
          guard let next = view.tokenizer.position(
            from: position, toBoundary: .character, inDirection: direction),
            view.compare(position, to: next) != .orderedSame else { break }
          position = next
        }
        target = view.tokenizer.position(from: position, toBoundary: .word, inDirection: direction) ?? position
      }
      if let target {
        view.selectedTextRange = view.textRange(from: target, to: target)
        (view as? EditingView)?.revealCaret()
      }
    }

    func perform(_ key: TextKey, in view: UITextView) {
      guard view.isEditable, settleInput(view) else { return }
      let range = view.selectedRange
      guard range.location != NSNotFound else { return }
      let start = UInt32(range.location)
      let end = UInt32(NSMaxRange(range))
      var change: EditorChange?
      switch key {
      case .undo: view.undoManager?.undo()
      case .redo: view.undoManager?.redo()
      case .bold, .italic, .link:
        guard Range(range, in: view.text) != nil else { return }
        change = applyNoteAction(
          source: view.text, start: start, end: end,
          action: key == .bold ? .bold : key == .italic ? .italic : .wikiLink)
      case .format:
        guard let editor = view as? EditingView else { return }
        if editor.inputView == nil { editor.showPanel(self) } else { editor.showKeyboard() }
      case .lineStart, .lineEnd, .previousWord, .nextWord:
        moveCaret(key, in: view)
      case .heading, .addTask:
        change = applyNoteAction(
          source: view.text, start: start, end: end,
          action: key == .heading ? .cycleHeading : .task)
      case .colon, .dash:
        view.insertText(key == .colon ? ":" : "-")
      case .indent, .outdent:
        change = note
          ? indentList(source: view.text, start: start, end: end, outdent: key == .outdent)
          : BaseSource.indent(view.text, range: range, outdent: key == .outdent)
      case .findInNote: view.findInteraction?.presentFindNavigator(showingReplace: false)
      default: break
      }
      if let change { apply(change, in: view) } else { update(view) }
    }
  }
}

private final class ToolbarKey: UIButton {
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    bounds.contains(point)
  }
}

private final class KeyRow: UIStackView {
  weak var formatKey: UIButton?

  override func layoutSubviews() {
    super.layoutSubviews()
    guard !arrangedSubviews.isEmpty else { return }
    let width = max(0, bounds.width - (formatKey == nil ? 0 : Tokens.rowIos))
    let step = width / CGFloat(arrangedSubviews.count)
    // Share each whole-point edge, including in accessibility frames.
    var left: CGFloat = 0
    for (index, key) in arrangedSubviews.enumerated() {
      let right = (CGFloat(index + 1) * step).rounded()
      key.frame = CGRect(x: left, y: 0, width: right - left, height: bounds.height)
      left = right
    }
    formatKey?.frame = CGRect(x: left, y: 0, width: max(0, bounds.width - left), height: bounds.height)
  }

  override var intrinsicContentSize: CGSize {
    let count = arrangedSubviews.count + (formatKey == nil ? 0 : 1)
    return CGSize(width: CGFloat(count) * Tokens.rowIos, height: Tokens.rowIos)
  }
}
