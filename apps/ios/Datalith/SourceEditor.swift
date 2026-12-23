import SwiftUI

private final class EditingView: UITextView {
  private var divided = false

  override func layoutSubviews() {
    super.layoutSubviews()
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
    private var list: Bool?
    init(_ document: Autosave, note: Bool) {
      self.note = note
      self.document = document
    }

    func textViewDidChange(_ view: UITextView) {
      document.edit(view.text)
      view.scrollRangeToVisible(view.selectedRange)
      update(view)
    }

    func textViewDidChangeSelection(_ view: UITextView) {
      document.selection = view.selectedRange
      update(view)
    }

    func update(_ view: UITextView) {
      let source = view.text as NSString
      let line = source.lineRange(
        for: NSRange(location: min(view.selectedRange.location, source.length), length: 0))
      let current = source.substring(with: line)
      let inList =
        current.range(of: #"^\s*(?:[-*+]|\d+[.)])\s"#, options: .regularExpression) != nil
      guard list != inList else { return }
      list = inList
      func action(_ command: TextKey) -> UIAction {
        var title = text(key: command)
        var icon: UIImage?
        switch command {
        case .bold: title = "B"
        case .italic: title = "I"
        case .heading: title = "H"
        case .redo: icon = Pixel("undo").artworkImage.withHorizontallyFlippedOrientation()
        default: icon = Pixel(Self.icon(command)).artworkImage
        }
        icon?.accessibilityLabel = text(key: command)
        let action = UIAction(title: title, image: icon) { [weak view] _ in
          if let view, view.isEditable { Self.perform(command, in: view) }
        }
        action.accessibilityLabel = text(key: command)
        return action
      }
      var commands: [TextKey] = [.undo, .redo]
      if note {
        commands += [.bold, .italic, .link]
        commands += inList ? [.indent, .outdent] : [.heading, .addTask]
      }
      commands.append(.findInNote)

      // One momentary group keeps UIKit from moving individual keys into overflow.
      let control = UISegmentedControl(frame: .zero, actions: commands.map(action))
      control.isMomentary = true
      for index in commands.indices {
        control.setWidth(Tokens.rowIos - Tokens.space1, forSegmentAt: index)
      }
      let item = UIBarButtonItem(customView: control)
      item.hidesSharedBackground = true
      item.isPaddingRemoved = true
      toolbar.items = [item]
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

    private static func perform(_ key: TextKey, in view: UITextView) {
      switch key {
      case .undo: view.undoManager?.undo()
      case .redo: view.undoManager?.redo()
      case .bold: Self.wrap(view, "**", "**")
      case .italic: Self.wrap(view, "*", "*")
      case .link: Self.wrap(view, "[[", "]]")
      case .heading: Self.prefix(view, "# ")
      case .addTask: Self.prefix(view, "- [ ] ")
      case .indent: Self.prefix(view, "    ")
      case .outdent: Self.prefix(view, "")
      case .findInNote: view.findInteraction?.presentFindNavigator(showingReplace: false)
      default: break
      }
    }

    private static func wrap(_ view: UITextView, _ left: String, _ right: String) {
      let range = view.selectedRange
      guard range.location != NSNotFound else { return }
      let value = view.text as NSString
      let before = range.location - left.utf16.count
      let after = NSMaxRange(range) + right.utf16.count
      let selected = value.substring(with: range)
      if before >= 0, after <= value.length,
        value.substring(with: NSRange(location: before, length: after - before)) == left + selected
          + right
      {
        view.selectedRange = NSRange(location: before, length: after - before)
        view.insertText(selected)
        view.selectedRange = NSRange(location: before, length: range.length)
      } else {
        view.insertText(left + selected + right)
        view.selectedRange = NSRange(
          location: range.location + left.utf16.count, length: range.length)
      }
    }

    private static func prefix(_ view: UITextView, _ marker: String) {
      let range = view.selectedRange
      guard range.location != NSNotFound else { return }
      let source = view.text as NSString
      let line = source.lineRange(for: range)
      let leading = source.substring(with: line).prefix(4).prefix { $0 == " " || $0 == "\t" }
      let count = marker.isEmpty ? leading.count : 0
      guard !marker.isEmpty || count > 0 else { return }
      view.selectedRange = NSRange(location: line.location, length: count)
      if marker.isEmpty { view.deleteBackward() } else { view.insertText(marker) }
      let offset = max(line.location, range.location + marker.utf16.count - count)
      view.selectedRange = NSRange(
        location: offset, length: min(range.length, view.text.utf16.count - offset))
    }
  }
}
