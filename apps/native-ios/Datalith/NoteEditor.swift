import SwiftUI

struct NoteEditor: View {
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

  struct Completion: Equatable {
    let label: String
    let target: String
    let folder: String?
  }
  var completions: [Completion] = []
  @ObservationIgnored var queryTask: Task<Void, Never>?
  @ObservationIgnored var context: WikiContext?

  struct WikiContext: Equatable {
    let range: NSRange
    let query: String

    @MainActor init?(_ editor: UITextView) {
      let text = editor.text as NSString
      let caret = editor.selectedRange
      guard caret.length == 0, caret.location <= text.length else { return nil }
      var start = 0
      text.getLineStart(&start, end: nil, contentsEnd: nil, for: caret)
      let open = text.range(
        of: "[[", options: .backwards,
        range: NSRange(location: start, length: caret.location - start))
      guard open.location != NSNotFound else { return nil }
      let prefix = text.substring(
        with: NSRange(location: NSMaxRange(open), length: caret.location - NSMaxRange(open)))
      query = prefix.trimmingCharacters(in: .whitespaces)
      guard query.count >= 3, !query.contains("]]"), !query.contains("|"), !query.contains("#")
      else { return nil }
      let closed =
        caret.location + 2 <= text.length
        && text.substring(with: NSRange(location: caret.location, length: 2)) == "]]"
      range = NSRange(
        location: open.location, length: caret.location - open.location + (closed ? 2 : 0))
    }
  }

  func updateSuggestions(_ view: UITextView, model: AppModel) {
    let next = model.documentKind == .note ? WikiContext(view) : nil
    guard next != context else { return }
    queryTask?.cancel()
    context = next
    completions = []
    guard let next, let service = model.service, let file = model.path else { return }
    queryTask = Task {
      let matches = await service.suggestions(next.query, from: file)
      var items: [Completion] = []
      for match in matches {
        guard !Task.isCancelled, let target = await service.insertionTarget(for: match) else {
          return
        }
        let folder = match.path.parentKey
        items.append(
          Completion(
            label: match.label, target: target,
            folder: target == match.label ? nil : (folder.isEmpty ? "/" : folder)))
      }
      if !Task.isCancelled && context == next { completions = items }
    }
  }

  func accept(_ item: Completion) {
    guard let editor, let context, WikiContext(editor) == context else { return }
    replace(editor, context.range, "[[" + item.target + "]]")
    editor.selectedRange = NSRange(
      location: context.range.location + item.target.utf16.count + 4, length: 0)
  }
  @ObservationIgnored weak var editor: UITextView?
  var finish: () -> Void = {}
  var markdown = true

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
    guard markdown else { return }
    let source = editor.text as NSString
    let range = editor.selectedRange
    if action == "Heading" || action == "Task" {
      let line = source.lineRange(for: NSRange(location: range.location, length: 0))
      let text = source.substring(with: line)
      let heading = text.prefix { $0 == "#" }.count
      let old =
        action == "Heading" && heading > 0 && text.dropFirst(heading).first == " " ? heading + 1 : 0
      let prefix =
        action == "Task"
        ? "- [ ] " : old >= 4 ? "" : String(repeating: "#", count: max(1, old)) + " "
      replace(editor, NSRange(location: line.location, length: old), prefix)
      let location = max(line.location, range.location - old) + prefix.utf16.count
      editor.selectedRange = NSRange(
        location: location, length: min(range.length, (editor.text as NSString).length - location))
    } else if action == "Bold" || action == "Italic" {
      let edit = EmphasisEdit(source: source, selection: range, marker: action == "Bold" ? "**" : "*")
      replace(editor, edit.range, edit.text)
      editor.selectedRange = edit.selection
    } else {
      let markers = ("[[", "]]")
      let selected = source.substring(with: range)
      if selected.utf16.count >= markers.0.count + markers.1.count,
        selected.hasPrefix(markers.0), selected.hasSuffix(markers.1)
      {
        let inner = String(selected.dropFirst(markers.0.count).dropLast(markers.1.count))
        replace(editor, range, inner)
        editor.selectedRange = NSRange(location: range.location, length: inner.utf16.count)
      } else {
        replace(editor, range, markers.0 + selected + markers.1)
        editor.selectedRange = NSRange(
          location: range.location + markers.0.utf16.count, length: range.length)
      }
    }
    editor.scrollRangeToVisible(editor.selectedRange)
  }

  func replace(_ view: UITextView, _ range: NSRange, _ text: String) {
    guard let start = view.position(from: view.beginningOfDocument, offset: range.location),
      let end = view.position(from: start, offset: range.length),
      let input = view.textRange(from: start, to: end)
    else { return }
    view.replace(input, withText: text)
  }
}

/// The formatting items scroll independently of Done on narrow keyboards.
private final class EditorToolbar: UIToolbar {
  private let strip = UIScrollView()
  private let actions = UIToolbar()
  private let controls: EditorControls
  private var suggestions: [EditorControls.Completion]?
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

  func updateItems(_ values: [EditorControls.Completion]) {
    guard values != suggestions else { return }
    suggestions = values
    let buttons: [UIBarButtonItem]
    if values.isEmpty {
      let formatting = [("Heading", "heading"), ("Bold", "bold"), ("Italic", "italic"),
                        ("Wikilink", "link"), ("Task", "todo")]
      buttons = ((controls.markdown ? formatting : []) + [("Undo", "undo"), ("Redo", "undo")]).map { label, icon in
        Theme.barItem(icon, label: label, id: "editor." + label.lowercased(), flipped: label == "Redo") {
          [weak controls] in controls?.apply(label)
        }
      }
    } else {
      buttons = values.map { value in
        let title = [value.label, value.folder].compactMap { $0 }.joined(separator: " · ")
        let item = UIBarButtonItem(title: title, primaryAction: UIAction { [weak controls] _ in controls?.accept(value) })
        item.width = max(44, ceil((title as NSString).size(withAttributes: [.font: UIFont.preferredFont(forTextStyle: .body)]).width) + 32)
        return item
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
  var initialCaretY: CGFloat?
  var focusOnOpen = false
  weak var controls: EditorControls?
  private var lastViewport = CGSize.zero

  override var keyCommands: [UIKeyCommand]? {
    let shortcuts: [(String, Selector, String)] = [
      ("b", #selector(markBold(_:)), "Bold"),
      ("i", #selector(markItalic(_:)), "Italic"),
      ("k", #selector(insertWikilink(_:)), "Wikilink"),
      ("e", #selector(finishEditing(_:)), "Done"),
      (UIKeyCommand.inputEscape, #selector(finishEditing(_:)), "Done"),
    ]
    return shortcuts.map { input, action, title in
      let command = UIKeyCommand(
        input: input, modifierFlags: input == UIKeyCommand.inputEscape ? [] : .command,
        action: action)
      command.discoverabilityTitle = title
      command.wantsPriorityOverSystemBehavior = true
      return command
    }
  }

  override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    switch action {
    case #selector(markBold(_:)), #selector(markItalic(_:)),
      #selector(toggleBoldface(_:)), #selector(toggleItalics(_:)),
      #selector(insertWikilink(_:)), #selector(finishEditing(_:)):
      return isEditable && controls != nil
    default:
      return super.canPerformAction(action, withSender: sender)
    }
  }

  @objc private func markBold(_ sender: Any?) { controls?.apply("Bold") }
  @objc private func markItalic(_ sender: Any?) { controls?.apply("Italic") }
  override func toggleBoldface(_ sender: Any?) { controls?.apply("Bold") }
  override func toggleItalics(_ sender: Any?) { controls?.apply("Italic") }
  @objc private func insertWikilink(_ sender: Any?) { controls?.apply("Wikilink") }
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

private struct SourceEditor: UIViewRepresentable {
  let model: AppModel
  let controls: EditorControls
  @Environment(\.colorScheme) var scheme
  @Environment(\.themeRevision) var appearance
  @Environment(\.dynamicTypeSize) var size

  final class Coordinator: NSObject, UITextViewDelegate {
    let model: AppModel
    let controls: EditorControls
    var lastSize: DynamicTypeSize?
    var appearance = -1
    var lastScheme: ColorScheme?
    init(_ model: AppModel, _ controls: EditorControls) {
      self.model = model
      self.controls = controls
    }
    func textViewDidChangeSelection(_ textView: UITextView) {
      controls.updateSuggestions(textView, model: model)
      DispatchQueue.main.async { (textView as? CaretTextView)?.revealCaret() }
    }
    func textViewDidChange(_ view: UITextView) {
      model.edited(view.text)
      controls.updateSuggestions(view, model: model)
      if view.markedTextRange == nil { style(view) }
    }
    func textView(
      _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
    ) -> Bool {
      guard model.documentKind == .note, text == "\n", range.length == 0 else { return true }
      let source = view.text as NSString
      let line = source.lineRange(for: range)
      let before = source.substring(
        with: NSRange(location: line.location, length: range.location - line.location))
      guard let match = before.firstMatch(of: /^(\s*)([-*]|[0-9]+\.)( +)(\[[ xX]\] +)?(.*)$/) else {
        return true
      }
      let (_, indent, bullet, spaces, task, body) = match.output
      let after = source.substring(
        with: NSRange(location: range.location, length: NSMaxRange(line) - range.location))
      if body.trimmingCharacters(in: .whitespaces).isEmpty
        && after.trimmingCharacters(in: .newlines).isEmpty
      {
        controls.replace(view, NSRange(location: line.location, length: before.utf16.count), "")
      } else {
        var next = String(bullet)
        if bullet.last == ".", let n = Int(bullet.dropLast()), n < Int.max { next = "\(n + 1)." }
        controls.replace(view, range, "\n" + indent + next + spaces + (task == nil ? "" : "[ ] "))
      }
      return false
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
      if model.documentKind == .base {
        for match in text.matches(of: /(?m)^\s*(?:-\s+)?([\w.%-]+)(?=:)/) {
          storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.property", fallback: Theme.link), range: NSRange(match.1.startIndex..<match.1.endIndex, in: text))
        }
        for match in text.matches(of: /"[^"\n]*"|'[^'\n]*'/) {
          storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.string", fallback: Theme.success), range: NSRange(match.range, in: text))
        }
        for match in text.matches(of: /(?m)^\s*#.*$/) {
          storage.addAttribute(.foregroundColor, value: Theme.ui("highlight:syntax.comment", fallback: UIColor(Theme.muted)), range: NSRange(match.range, in: text))
        }
        return
      }
      guard model.documentKind == .note else { return }
      for match in text.matches(of: /(?m)^(#{1,6}) .+$/) {
        storage.addAttribute(
          .font, value: ThemeFonts.ui(.code, .title3, traits: view.traitCollection).withTraits(.traitBold),
          range: NSRange(match.range, in: text))
      }
      for match in text.matches(of: /(?m)^\s*(?:#{1,6}|[-*]|[0-9]+\.) |\*\*|\[\[|\]\]|\[[ xX]\]/) {
        storage.addAttribute(
          .foregroundColor, value: Theme.ui("muted.foreground", fallback: .secondaryLabel), range: NSRange(match.range, in: text))
      }
      if text.hasPrefix("---"), let end = text.range(of: "\n---") {
        storage.addAttributes(
          [
            .font: body,
            .foregroundColor: Theme.ui("muted.foreground", fallback: .secondaryLabel),
          ],
          range: NSRange(text.startIndex..<end.upperBound, in: text))
      }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(model, controls) }
  func makeUIView(context: Context) -> UITextView {
    let view = CaretTextView(usingTextLayoutManager: true)
    view.initialCaretY = model.editorAnchorY
    view.focusOnOpen = model.focusEditorOnOpen
    view.contentInsetAdjustmentBehavior = .never
    view.isEditable = true
    view.backgroundColor = .clear
    view.accessibilityLabel = model.documentKind == .note ? "Markdown source" : model.documentKind == .base ? "YAML definition" : "Plain text source"
    view.accessibilityIdentifier = "noteEditor"
    view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.autocapitalizationType = model.documentKind == .note ? .sentences : .none
    view.autocorrectionType = model.documentKind == .base ? .no : .default
    view.controls = controls
    view.clipsToBounds = true
    view.text = model.source
    view.delegate = context.coordinator
    controls.queryTask?.cancel()
    controls.context = nil
    controls.completions = []
    controls.markdown = model.documentKind == .note
    view.inputAccessoryView = EditorToolbar(controls: controls)
    controls.editor = view
    controls.finish = { [weak view, model] in
      view?.window?.endEditing(true)
      Task { await model.done() }
    }
    view.selectedRange = NSRange(location: min(model.caret, view.text.utf16.count), length: 0)
    return view
  }
  func updateUIView(_ view: UITextView, context: Context) {
    let bar = view.inputAccessoryView as? EditorToolbar
    bar?.updateItems(controls.completions)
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
