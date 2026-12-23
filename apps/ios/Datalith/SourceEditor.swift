import SwiftUI

private final class EditingView: UITextView {
  private var divided = false
  private var lastHeight: CGFloat = 0

  func revealCaret() {
    guard isFirstResponder, let selection = selectedTextRange else { return }
    let rect = caretRect(for: selection.end)
    scrollRectToVisible(rect.insetBy(dx: 0, dy: -rect.height), animated: false)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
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

  func makeCoordinator() -> Coordinator { Coordinator(document, note: note) }

  func makeUIView(context: Context) -> UITextView {
    makeTextView(coordinator: context.coordinator)
  }

  func makeTextView(coordinator: Coordinator) -> UITextView {
    let view = EditingView(usingTextLayoutManager: true)
    document.editor = view
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.smartInsertDeleteType = .no
    view.text = document.value
    view.isFindInteractionEnabled = true
    view.backgroundColor = .clear
    view.alwaysBounceVertical = true
    view.selectedRange = document.selection
    view.delegate = coordinator
    view.inputAccessoryView = coordinator.toolbar
    coordinator.toolbar.sizeToFit()
    return view
  }

  func updateUIView(_ view: UITextView, context: Context) {
    if view.isEditable != enabled { view.isEditable = enabled }
    let face = note ? fonts.reading : fonts.code
    view.font =
      UIFont(name: face.postScriptName(bold: false), size: bodyPoints)
      ?? .preferredFont(forTextStyle: .body)
    view.tintColor = UIColor(Color(rgba: colors.accent))
    view.textColor = UIColor(Color(rgba: colors.text))
    let coordinator = context.coordinator
    coordinator.path = path
    coordinator.catalog = catalog
    coordinator.accent = view.tintColor
    coordinator.toolbar.tintColor = view.textColor
    coordinator.update(view)
    if enabled && coordinator.sizeClass != sizeClass {
      coordinator.sizeClass = sizeClass
      // Collapsing the split view can resign the editor during the transition.
      DispatchQueue.main.async {
        guard view.window != nil, view.isEditable,
          view.findInteraction?.isFindNavigatorVisible != true
        else { return }
        view.becomeFirstResponder()
        view.scrollRangeToVisible(view.selectedRange)
      }
    }
  }

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    let toolbar = UIToolbar()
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

    func textViewDidChange(_ view: UITextView) {
      document.edit(view.text)
      (view as? EditingView)?.revealCaret()
      update(view)
    }

    func textViewDidChangeSelection(_ view: UITextView) {
      guard !applying else { return }
      document.selection = view.selectedRange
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
      guard note, !applying, view.markedTextRange == nil, text == "\n", range.length == 0,
        range == view.selectedRange,
        let change = continueList(source: view.text, cursor: UInt32(range.location))
      else { return true }
      apply(change, in: view)
      return false
    }

    func apply(_ change: EditorChange, in view: UITextView) {
      guard view.isEditable, view.markedTextRange == nil, document.editor === view else { return }
      let before = view.text as NSString
      let after = change.source as NSString
      let oldText = view.text ?? ""
      func matching<A: Sequence, B: Sequence>(_ a: A, _ b: B) -> Int
      where A.Element == Character, B.Element == Character {
        var count = 0
        for (lhs, rhs) in zip(a, b) {
          guard lhs.utf8.elementsEqual(rhs.utf8) else { break }
          count += lhs.utf16.count
        }
        return count
      }
      let prefix = matching(oldText, change.source)
      let suffix = matching(
        before.substring(from: prefix).reversed(), after.substring(from: prefix).reversed())
      let old = NSRange(location: prefix, length: before.length - prefix - suffix)
      let replacement = after.substring(
        with: NSRange(location: prefix, length: after.length - prefix - suffix))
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
      document.selection = view.selectedRange
      if !document.value.utf8.elementsEqual(view.text.utf8) { document.edit(view.text) }
      (view as? EditingView)?.revealCaret()
      update(view)
    }

    func update(_ view: UITextView) {
      guard !applying else { return }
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
          let inList = styles.list
          let indentation = inList ? listIndentation(source: source, start: start, end: end) : nil
          let links =
            note && start == end
            ? catalog?.linkSuggestions(current: path, source: source, cursor: start) : nil
          return (styles, indentation, links ?? [])
        }.value
        guard !Task.isCancelled, let self, let view, document.editor === view,
          range == view.selectedRange, source.utf8.elementsEqual(view.text.utf8)
        else { return }
        let (styles, indentation, links) = result
        configure(view, inList: styles.list)
        for (command, button) in buttons {
          switch command {
          case .undo: button.isEnabled = view.undoManager?.canUndo == true
          case .redo: button.isEnabled = view.undoManager?.canRedo == true
          case .indent: button.isEnabled = indentation?.canIndent == true
          case .outdent: button.isEnabled = indentation?.canOutdent == true
          case .bold: button.isSelected = styles.bold
          case .italic: button.isSelected = styles.italic
          case .heading: button.isSelected = styles.heading
          case .addTask: button.isSelected = styles.task
          case .link: button.isSelected = styles.link
          default: break
          }
          button.tintColor = button.isSelected ? accent : toolbar.tintColor
          button.layer.borderWidth = button.isSelected ? Tokens.focusWidth : 0
          button.layer.borderColor = accent.cgColor
          button.backgroundColor =
            button.isSelected ? accent.withAlphaComponent(Tokens.opacityDisabled) : .clear
        }
        let shown = view.isFirstResponder && view.markedTextRange == nil ? links : []
        if document.suggestions != shown { document.suggestions = shown }
      }
    }

    func accept(_ item: LinkSuggestion, in view: UITextView) {
      guard let catalog, view.selectedRange.length == 0 else { return }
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
        keys += inList ? [.indent, .outdent] : [.heading, .addTask]
      }
      keys.append(.findInNote)
      guard commands != keys else { return }
      commands = keys
      buttons = [:]
      let row = UIStackView()
      for command in commands {
        let button = UIButton(
          type: .system,
          primaryAction: UIAction { [weak self, weak view] _ in
            if let view, view.isEditable, view.markedTextRange == nil {
              self?.perform(command, in: view)
            }
          })
        button.accessibilityLabel = text(key: command)
        switch command {
        case .bold, .italic, .heading:
          button.setTitle(command == .bold ? "B" : command == .italic ? "I" : "H", for: .normal)
          button.titleLabel?.font =
            command == .italic
            ? .italicSystemFont(ofSize: UIFont.labelFontSize)
            : .boldSystemFont(ofSize: UIFont.labelFontSize)
        case .redo:
          button.setImage(
            Pixel("undo").artworkImage.withHorizontallyFlippedOrientation(), for: .normal)
        default: button.setImage(Pixel(Self.icon(command)).artworkImage, for: .normal)
        }
        buttons[command] = button
        row.addArrangedSubview(button)
        button.widthAnchor.constraint(equalToConstant: Tokens.rowIos).isActive = true
      }
      let scroll = KeyScroll()
      scroll.showsHorizontalScrollIndicator = false
      scroll.addSubview(row)
      row.translatesAutoresizingMaskIntoConstraints = false
      let guide = scroll.contentLayoutGuide
      NSLayoutConstraint.activate([
        row.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
        row.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
        row.topAnchor.constraint(equalTo: guide.topAnchor),
        row.bottomAnchor.constraint(equalTo: guide.bottomAnchor),
        row.heightAnchor.constraint(equalToConstant: Tokens.rowIos),
      ])
      scroll.keyCount = commands.count
      let item = UIBarButtonItem(customView: scroll)
      item.hidesSharedBackground = true
      item.isPaddingRemoved = true
      toolbar.items = [.flexibleSpace(), item, .flexibleSpace()]
    }

    static func icon(_ key: TextKey) -> String {
      switch key {
      case .undo, .redo: return "undo"
      case .link: return "link"
      case .addTask: return "todo"
      case .indent: return "arrow-right"
      case .outdent: return "arrow-left"
      default: return "search"
      }
    }

    func perform(_ key: TextKey, in view: UITextView) {
      let range = view.selectedRange
      guard range.location != NSNotFound else { return }
      let start = UInt32(range.location)
      let end = UInt32(NSMaxRange(range))
      var change: EditorChange?
      switch key {
      case .undo: view.undoManager?.undo()
      case .redo: view.undoManager?.redo()
      case .bold, .italic, .link:
        change = formatSelection(
          source: view.text, start: start, end: end,
          style: key == .bold ? .bold : key == .italic ? .italic : .wikiLink)
      case .heading, .addTask:
        let marker = key == .heading ? "# " : "- [ ] "
        let source = view.text as NSString
        let location = source.lineRange(for: range).location
        let count = UInt32(marker.utf16.count)
        change = EditorChange(
          source: source.replacingCharacters(
            in: NSRange(location: location, length: 0), with: marker), start: start + count,
          end: end + count)
      case .indent, .outdent:
        change = indentList(source: view.text, start: start, end: end, outdent: key == .outdent)
      case .findInNote: view.findInteraction?.presentFindNavigator(showingReplace: false)
      default: break
      }
      if let change { apply(change, in: view) } else { update(view) }
    }
  }
}

private final class KeyScroll: UIScrollView {
  var keyCount = 0
  override var intrinsicContentSize: CGSize {
    CGSize(width: CGFloat(keyCount) * Tokens.rowIos, height: Tokens.rowIos)
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    guard contentSize.width > bounds.width, bounds.width > 0 else {
      layer.mask = nil
      return
    }
    let mask = CAGradientLayer()
    mask.frame = bounds
    mask.startPoint = CGPoint(x: 0, y: 0.5)
    mask.endPoint = CGPoint(x: 1, y: 0.5)
    let ink = UIColor.label.cgColor
    mask.colors = [
      contentOffset.x > 0 ? UIColor.clear.cgColor : ink, ink, ink,
      bounds.maxX < contentSize.width ? UIColor.clear.cgColor : ink,
    ]
    mask.locations = [0, 0.05, 0.95, 1]
    layer.mask = mask
  }
}
