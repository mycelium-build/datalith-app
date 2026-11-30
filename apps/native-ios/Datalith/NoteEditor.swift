import SwiftUI

struct NoteEditor: View {
  let model: AppModel
  @State private var controls = EditorControls()

  var body: some View {
    VStack(spacing: 0) {
      SourceEditor(model: model, controls: controls)
      if controls.needsFallback {
        AccessoryFallback(controls: controls)
          .frame(height: EditorBar.height).background(.bar)
      }
    }

  }
}

@Observable @MainActor
final class EditorControls {
  var needsFallback = false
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
    let source = editor.text as NSString
    let range = editor.selectedRange
    if action == "Heading" || action == "Task" {
      let line = source.lineRange(for: NSRange(location: range.location, length: 0))
      let prefix = action == "Heading" ? "# " : "- [ ] "
      replace(editor, NSRange(location: line.location, length: 0), prefix)
      editor.selectedRange = NSRange(
        location: range.location + prefix.utf16.count, length: range.length)
    } else {
      let markers = action == "Bold" ? ("**", "**") : action == "Italic" ? ("*", "*") : ("[[", "]]")
      replace(editor, range, markers.0 + source.substring(with: range) + markers.1)
      editor.selectedRange = NSRange(
        location: range.location + markers.0.utf16.count, length: range.length)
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

private final class EditorBar: UIInputView {
  static var height: CGFloat { max(48, UIFont.preferredFont(forTextStyle: .body).lineHeight + 20) }
  override var intrinsicContentSize: CGSize {
    CGSize(width: UIView.noIntrinsicMetric, height: Self.height)
  }

  init(controls: EditorControls) {
    super.init(
      frame: CGRect(x: 0, y: 0, width: 360, height: Self.height), inputViewStyle: .keyboard)
    allowsSelfSizing = true
    let scroll = UIScrollView()
    scroll.showsHorizontalScrollIndicator = false
    let stack = UIStackView()
    let done = Self.button("Done", icon: "check", controls: controls)
    addSubview(scroll)
    addSubview(done)
    scroll.addSubview(stack)
    [scroll, done, stack].forEach { $0.translatesAutoresizingMaskIntoConstraints = false }
    for (name, title, icon) in [
      ("Heading", "H", ""), ("Bold", "B", ""), ("Italic", "I", ""),
      ("Task", "", "todo"), ("Wikilink", "[[ ]]", ""),
      ("Undo", "", "undo"), ("Redo", "", "undo"),
    ] {
      stack.addArrangedSubview(Self.button(name, title: title, icon: icon, controls: controls))
    }
    NSLayoutConstraint.activate([
      scroll.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor),
      scroll.topAnchor.constraint(equalTo: topAnchor),
      scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
      scroll.trailingAnchor.constraint(equalTo: done.leadingAnchor),
      done.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor, constant: -4),
      done.centerYAnchor.constraint(equalTo: centerYAnchor),
      stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
      stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
      stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
      stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
      stack.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
    ])
  }
  required init?(coder: NSCoder) { nil }

  private static func button(
    _ name: String, title: String = "", icon: String, controls: EditorControls
  ) -> UIButton {
    let button = UIButton(type: .system)
    if icon.isEmpty {
      button.setTitle(title, for: .normal)
    } else if let image = UIImage(named: icon) {
      let size = UIFontMetrics.default.scaledValue(for: 17)
      var symbol = UIGraphicsImageRenderer(size: CGSize(width: size, height: size)).image { _ in
        image.draw(in: CGRect(x: 0, y: 0, width: size, height: size))
      }
      if name == "Redo" { symbol = symbol.withHorizontallyFlippedOrientation() }
      button.setImage(symbol.withRenderingMode(.alwaysTemplate), for: .normal)
    }
    button.titleLabel?.font = UIFont.preferredFont(forTextStyle: .body)
      .withTraits(name == "Bold" ? .traitBold : name == "Italic" ? .traitItalic : [])
    button.titleLabel?.adjustsFontForContentSizeCategory = true
    button.tintColor =
      name == "Done" ? Theme.ui("accent.background", fallback: .systemBlue) : .label
    button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    button.accessibilityLabel = name
    button.accessibilityIdentifier = "editor." + name.lowercased()
    button.addAction(UIAction { _ in controls.apply(name) }, for: .touchUpInside)
    return button
  }
}

private struct AccessoryFallback: UIViewRepresentable {
  let controls: EditorControls
  func makeUIView(context: Context) -> EditorBar { EditorBar(controls: controls) }
  func updateUIView(_ view: EditorBar, context: Context) {}
}

private final class CaretTextView: UITextView {
  var initialCaretY: CGFloat?
  private var lastViewport = CGSize.zero
  private var lastOverlap: CGFloat = -1

  override func layoutSubviews() {
    super.layoutSubviews()
    guard window != nil else { return }
    let overlap: CGFloat
    if let bar = inputAccessoryView, bar.window != nil {
      let top = convert(bar.bounds, from: bar).minY
      overlap = min(bounds.height, max(0, bounds.maxY - top))
    } else {
      overlap = 0
    }
    guard lastViewport != bounds.size || abs(lastOverlap - overlap) > 0.5 else { return }
    lastViewport = bounds.size
    lastOverlap = overlap
    contentInset.bottom = overlap
    verticalScrollIndicatorInsets.bottom = overlap
    revealCaret()
  }

  func revealCaret() {
    guard let selection = selectedTextRange, isFirstResponder else { return }
    if let y = initialCaretY, bounds.width > 0, bounds.height > 0 {
      initialCaretY = nil
      layoutManager.ensureLayout(for: textContainer)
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
  @Environment(\.dynamicTypeSize) var size

  final class Coordinator: NSObject, UITextViewDelegate {
    let model: AppModel
    let controls: EditorControls
    var lastSize: DynamicTypeSize?
    init(_ model: AppModel, _ controls: EditorControls) {
      self.model = model
      self.controls = controls
    }
    func textViewDidBeginEditing(_ textView: UITextView) { controls.needsFallback = false }
    func textViewDidEndEditing(_ textView: UITextView) { controls.needsFallback = true }
    func textViewDidChangeSelection(_ textView: UITextView) {
      DispatchQueue.main.async { (textView as? CaretTextView)?.revealCaret() }
    }
    func textViewDidChange(_ view: UITextView) {
      model.edited(view.text)
      if view.markedTextRange == nil { style(view) }
    }
    func textView(
      _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
    ) -> Bool {
      guard text == "\n", range.length == 0 else { return true }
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
      let body = UIFont.preferredFont(forTextStyle: .body)
      storage.beginEditing()
      storage.setAttributes([.font: body, .foregroundColor: UIColor.label], range: all)
      let text = storage.string
      for match in text.matches(of: /(?m)^(#{1,6}) .+$/) {
        storage.addAttribute(
          .font, value: UIFont.preferredFont(forTextStyle: .title3).withTraits(.traitBold),
          range: NSRange(match.range, in: text))
      }
      for match in text.matches(of: /(?m)^\s*(?:#{1,6}|[-*]|[0-9]+\.) |\*\*|\[\[|\]\]|\[[ xX]\]/) {
        storage.addAttribute(
          .foregroundColor, value: UIColor.secondaryLabel, range: NSRange(match.range, in: text))
      }
      storage.endEditing()
      view.typingAttributes = [.font: body, .foregroundColor: UIColor.label]
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(model, controls) }
  func makeUIView(context: Context) -> UITextView {
    let view = CaretTextView(frame: .zero, textContainer: nil)
    view.initialCaretY = model.editorAnchorY
    view.contentInsetAdjustmentBehavior = .never
    view.isEditable = true
    view.backgroundColor = .clear
    view.accessibilityLabel = "Markdown source"
    view.accessibilityIdentifier = "noteEditor"
    view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.autocapitalizationType = .sentences
    view.inputAccessoryView = EditorBar(controls: controls)
    view.text = model.source
    view.delegate = context.coordinator
    controls.editor = view
    controls.finish = { [weak view] in
      if let view, var position = view.selectedTextRange?.end {
        let visible = view.bounds.inset(by: view.adjustedContentInset)
        if !visible.intersects(view.caretRect(for: position)),
          let top = view.closestPosition(
            to: CGPoint(x: view.textContainerInset.left, y: visible.minY + 1))
        {
          position = top
        }
        model.readingAnchor = (
          view.offset(from: view.beginningOfDocument, to: position),
          view.caretRect(for: position).minY - view.bounds.minY
        )
      }
      Task { await model.done() }
    }
    view.selectedRange = NSRange(location: min(model.caret, view.text.utf16.count), length: 0)
    DispatchQueue.main.async {
      view.becomeFirstResponder()
      view.revealCaret()
    }
    return view
  }
  func updateUIView(_ view: UITextView, context: Context) {
    let changed = view.text != model.source
    if changed {
      let selection = view.selectedRange
      view.text = model.source
      view.selectedRange = NSRange(
        location: min(selection.location, view.text.utf16.count), length: 0)
    }
    if changed || context.coordinator.lastSize != size {
      context.coordinator.lastSize = size
      context.coordinator.style(view)
      DispatchQueue.main.async { (view as? CaretTextView)?.revealCaret() }
    }
  }
}
