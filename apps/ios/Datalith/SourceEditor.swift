import SwiftUI

struct SourceEditor: UIViewRepresentable {
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.isEnabled) var enabled
  let document: Autosave
  let note: Bool

  func makeCoordinator() -> Coordinator { Coordinator(document, note: note) }

  func makeUIView(context: Context) -> UITextView {
    let view = UITextView(usingTextLayoutManager: true)
    view.text = document.value
    view.isFindInteractionEnabled = true
    view.adjustsFontForContentSizeCategory = true
    view.backgroundColor = .clear
    view.alwaysBounceVertical = true
    view.selectedRange = document.selection
    let coordinator = context.coordinator
    view.delegate = coordinator
    view.inputAccessoryView = coordinator.toolbar
    coordinator.toolbar.sizeToFit()
    coordinator.update(view)
    DispatchQueue.main.async {
      view.becomeFirstResponder()
      view.scrollRangeToVisible(view.selectedRange)
    }
    return view
  }

  func updateUIView(_ view: UITextView, context: Context) {
    if view.isEditable != enabled { view.isEditable = enabled }
    let face = note ? fonts.reading : fonts.code
    let base = UIFont.preferredFont(forTextStyle: .body)
    view.font = UIFont(name: face.postScriptName(bold: false), size: base.pointSize) ?? base
    view.tintColor = UIColor(Color(rgba: colors.accent))
    view.textColor = UIColor(Color(rgba: colors.text))
    context.coordinator.toolbar.tintColor = view.textColor
    context.coordinator.update(view)
  }

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    let document: Autosave
    let note: Bool
    let toolbar = UIToolbar()
    private var list: Bool?
    private var compact = false
    init(_ document: Autosave, note: Bool) {
      self.document = document
      self.note = note
    }

    func textViewDidChange(_ view: UITextView) {
      document.edit(view.text)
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
      let narrow = view.traitCollection.horizontalSizeClass != .regular
      guard list != inList || compact != narrow else { return }
      compact = narrow
      list = inList
      func action(
        _ key: TextKey, _ icon: String? = nil, title: String = "",
        run: @escaping (UITextView) -> Void
      ) -> UIAction {
        let button = UIAction(title: title, image: icon.map { Pixel($0).artworkImage }) {
          [weak view] _ in
          if let view { run(view) }
        }
        button.accessibilityLabel = text(key: key)
        return button
      }
      func key(_ key: TextKey, _ icon: String, run: @escaping (UITextView) -> Void)
        -> UIBarButtonItem
      {
        let item = UIBarButtonItem(primaryAction: action(key, icon, run: run))
        item.accessibilityLabel = text(key: key)
        return item
      }
      var items = [
        key(.undo, "undo") { $0.undoManager?.undo() },
        key(.redo, "undo") { $0.undoManager?.redo() },
      ]
      items[1].image = Pixel("undo").artworkImage.withHorizontallyFlippedOrientation()
      if note {
        let format = [
          action(.bold, title: compact ? text(key: .bold) : "B") { Self.wrap($0, "**", "**") },
          action(.italic, title: compact ? text(key: .italic) : "I") { Self.wrap($0, "*", "*") },
          action(.link, "link", title: compact ? text(key: .link) : "") {
            Self.wrap($0, "[[", "]]")
          },
        ]
        if compact {
          let menu = UIBarButtonItem(
            image: Pixel("ellipsis").artworkImage, menu: UIMenu(children: format))
          menu.accessibilityLabel = format.map(\.title).joined(separator: ", ")
          items.append(menu)
        } else {
          items += format.map { UIBarButtonItem(primaryAction: $0) }
        }
        if inList {
          items.append(key(.indent, "arrow-right") { Self.prefix($0, "    ") })
          items.append(key(.outdent, "arrow-left") { Self.prefix($0, "") })
        } else {
          items.append(
            UIBarButtonItem(primaryAction: action(.heading, title: "H") { Self.prefix($0, "# ") }))
          items.last?.accessibilityLabel = text(key: .heading)
          items.append(key(.addTask, "todo") { Self.prefix($0, "- [ ] ") })
        }
      }
      items.append(
        key(.findInNote, "search") {
          $0.findInteraction?.presentFindNavigator(showingReplace: false)
        })
      if #available(iOS 27, *) {
        items.first?.visibilityPriority = .high
        items.last?.visibilityPriority = .high
      }
      toolbar.items = items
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
