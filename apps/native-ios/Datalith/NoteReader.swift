import SwiftUI

extension UIFont {
  func withTraits(_ traits: UIFontDescriptor.SymbolicTraits) -> UIFont {
    guard
      let descriptor = fontDescriptor.withSymbolicTraits(
        fontDescriptor.symbolicTraits.union(traits))
    else { return self }
    return UIFont(descriptor: descriptor, size: 0)
  }
}

private let sourceOffset = NSAttributedString.Key("DatalithSourceOffset")
private let sourceLength = NSAttributedString.Key("DatalithSourceLength")
private let linkTarget = NSAttributedString.Key("DatalithTarget")

struct NoteReader: View {
  let model: AppModel
  @State private var images: [String: UIImage] = [:]
  var body: some View {
    GeometryReader { geo in
      ReadingText(images: images, width: geo.size.width, model: model)
    }
    .task(id: model.source) {
      guard let file = model.path, let service = model.service else { return }
      let loaded = await service.images(in: model.blocks, note: file)
      if !Task.isCancelled { images = loaded }
    }
  }
}

private struct ReadingText: UIViewRepresentable {
  let images: [String: UIImage]
  let width: CGFloat
  let model: AppModel
  @Environment(\.dynamicTypeSize) private var size

  final class Coordinator: NSObject, UITextViewDelegate {
    let model: AppModel
    var lastSource: String?
    var lastSize: DynamicTypeSize?
    var imageCount = 0
    var width: CGFloat = 0
    let path: String?
    init(_ model: AppModel) {
      self.model = model
      self.path = model.path
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
      if model.path == path, !model.editing, model.readingAnchor == nil,
        scrollView.isDragging || scrollView.isDecelerating
      {
        model.readerOffset = scrollView.contentOffset.y
      }
    }

    @MainActor @objc func tapped(_ recognizer: UITapGestureRecognizer) {
      guard let view = recognizer.view as? UITextView, view.selectedRange.length == 0 else {
        return
      }
      if view.attributedText.length == 0 {
        model.beginEditing(at: 0)
        return
      }
      let point = recognizer.location(in: view)
      if (view as? ReaderTextView)?.containsTable(at: point) == true { return }
      guard let position = view.closestPosition(to: point) else { return }
      let offset = view.offset(from: view.beginningOfDocument, to: position)
      let index = min(view.attributedText.length - 1, offset)
      var run = NSRange()
      let attributes = view.attributedText.attributes(at: index, effectiveRange: &run)
      if let target = attributes[linkTarget] as? String {
        activate(target)
      } else if let start = attributes[sourceOffset] as? Int {
        let length = attributes[sourceLength] as? Int ?? run.length
        model.readerOffset = view.contentOffset.y
        model.beginEditing(
          at: start + min(length, max(0, offset - run.location)),
          viewportY: view.caretRect(for: position).minY - view.bounds.minY)
      }
    }

    @MainActor func activate(_ target: String) {
      if let url = URL(string: target),
        ["https", "http", "mailto", "tel", "sms"].contains(url.scheme?.lowercased() ?? "")
      {
        UIApplication.shared.open(url)
      } else {
        Task { await model.follow(target) }
      }
    }

    func textView(
      _ textView: UITextView, primaryActionFor textItem: UITextItem,
      defaultAction: UIAction
    ) -> UIAction? {
      guard textItem.range.location < textView.attributedText.length,
        let target = textView.attributedText.attribute(
          linkTarget, at: textItem.range.location,
          effectiveRange: nil) as? String
      else { return defaultAction }
      return UIAction { [weak self] _ in self?.activate(target) }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(model) }

  func makeUIView(context: Context) -> ReaderTextView {
    let view = ReaderTextView(frame: .zero, textContainer: nil)
    // Access the TextKit 1 manager before setting text so table frames and glyphs
    // use the same layout container throughout the lifetime of the reader.
    _ = view.layoutManager
    view.isEditable = false
    view.isSelectable = true
    view.backgroundColor = .clear
    view.alwaysBounceVertical = true
    view.contentInsetAdjustmentBehavior = .never
    view.textContainerInset = UIEdgeInsets(top: 18, left: 18, bottom: 24, right: 18)
    view.accessibilityIdentifier = "noteReader"
    view.accessibilityLabel = model.title
    view.accessibilityCustomActions =
      model.writable
      ? [
        UIAccessibilityCustomAction(name: "Edit note") { _ in
          model.beginEditing(at: 0)
          return true
        }
      ] : []
    view.linkTextAttributes = [
      .foregroundColor: Theme.ui("accent.background", fallback: .link),
      .underlineStyle: NSUnderlineStyle.single.rawValue,
    ]
    view.delegate = context.coordinator
    view.addGestureRecognizer(
      UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tapped)))
    return view
  }

  func updateUIView(_ view: ReaderTextView, context: Context) {
    let c = context.coordinator
    guard
      c.lastSource != model.source || c.lastSize != size || c.imageCount != images.count
        || c.width != width
    else { return }
    c.lastSource = model.source
    c.lastSize = size
    c.imageCount = images.count
    c.width = width
    view.attributedText = richText(traits: view.traitCollection) {
      [weak view, weak c] text, index in
      if let target = text.attribute(linkTarget, at: index, effectiveRange: nil) as? String {
        c?.activate(target)
      } else {
        var run = NSRange()
        if let source = text.attribute(sourceOffset, at: index, effectiveRange: &run) as? Int {
          c?.model.readerOffset = view?.contentOffset.y ?? 0
          c?.model.beginEditing(at: source + index - run.location)
        }
      }
    }
    view.installTables()
    if let anchor = model.readingAnchor {
      view.restorePosition = { view in
        view.layoutManager.ensureLayout(for: view.textContainer)
        let text = view.attributedText!
        var nearest = 0
        text.enumerateAttributes(in: NSRange(location: 0, length: text.length)) {
          attributes, range, stop in
          guard let start = attributes[sourceOffset] as? Int else { return }
          if start > anchor.offset {
            stop.pointee = true
            return
          }
          let distance = anchor.offset - start
          nearest = range.location + min(distance, range.length)
          if let length = attributes[sourceLength] as? Int, length > 0, distance < length {
            stop.pointee = true
          }
        }
        guard let position = view.position(from: view.beginningOfDocument, offset: nearest) else {
          return
        }
        let rect = view.caretRect(for: position)
        let used = view.layoutManager.usedRect(for: view.textContainer)
        let limit = max(
          0,
          used.maxY + view.textContainerInset.top + view.textContainerInset.bottom
            - view.bounds.height)
        let offset = min(limit, max(0, rect.minY - anchor.y))
        view.setContentOffset(CGPoint(x: 0, y: offset), animated: false)
        model.readerOffset = offset
        model.readingAnchor = nil
      }
    } else if model.readerOffset > 0 {
      let offset = model.readerOffset
      view.restorePosition = { $0.setContentOffset(CGPoint(x: 0, y: offset), animated: false) }
    }
  }

  private func richText(
    traits: UITraitCollection, activate: @escaping (NSAttributedString, Int) -> Void
  ) -> NSAttributedString {
    let result = NSMutableAttributedString()
    let ink = Theme.ui("foreground", fallback: .label)
    let muted = Theme.ui("muted.foreground", fallback: .secondaryLabel)
    for (index, block) in model.blocks.enumerated() {
      let paragraph = NSMutableParagraphStyle()
      paragraph.paragraphSpacing = block.kind == .frontmatter ? 3 : block.kind == .listItem ? 4 : 12
      paragraph.lineSpacing = 2
      paragraph.firstLineHeadIndent =
        CGFloat(block.quoteDepth) * 12 + (block.kind == .listItem ? CGFloat(block.level) * 14 : 0)
      paragraph.headIndent = paragraph.firstLineHeadIndent + (block.kind == .listItem ? 18 : 0)
      let style: UIFont.TextStyle =
        switch block.kind {
        case .heading: block.level == 1 ? .title1 : block.level == 2 ? .title2 : .headline
        case .frontmatter: .footnote
        default: .body
        }
      let font = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits)
      let base: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: block.kind == .frontmatter || block.quoteDepth > 0 ? muted : ink,
        .paragraphStyle: paragraph, sourceOffset: Int(block.source.location), sourceLength: 0,
      ]
      func append(_ text: String) {
        result.append(NSAttributedString(string: text, attributes: base))
      }
      if block.quoteDepth > 0 { append("▏") }
      if block.kind == .listItem {
        if let checked = block.task {
          append(checked ? "☑  " : "☐  ")
        } else {
          append(block.number.map { "\($0).  " } ?? "•  ")
        }
      }
      if block.kind == .rule { append("────────") }
      var cells: [[NSMutableAttributedString]] = []
      for span in block.spans {
        var attributes = base
        var face =
          span.code || block.kind == .frontmatter
          ? UIFont.monospacedSystemFont(ofSize: font.pointSize, weight: .regular) : font
        if span.bold || block.kind == .heading { face = face.withTraits(.traitBold) }
        if span.italic { face = face.withTraits(.traitItalic) }
        attributes[.font] = face
        attributes[sourceOffset] = Int(span.source.location)
        attributes[sourceLength] = Int(span.source.length)
        if span.code { attributes[.backgroundColor] = UIColor.secondarySystemFill }
        if let target = span.target {
          attributes[linkTarget] = target
          attributes[.link] = URL(string: "datalith-link:open")
        }
        if span.image, let key = span.target, let image = images[key] {
          let attachment = NSTextAttachment()
          let w = min(image.size.width, max(1, width - 48))
          attachment.image = image
          attachment.accessibilityLabel = span.text
          attachment.bounds = CGRect(
            x: 0, y: 0, width: w, height: w * image.size.height / max(1, image.size.width))
          attributes[.attachment] = attachment
          result.append(NSAttributedString(string: "\u{fffc}", attributes: attributes))
          continue
        }
        var label = span.text.isEmpty && span.image ? span.target ?? "" : span.text
        if block.kind == .frontmatter, let first = label.firstIndex(of: "\n"),
          let last = label.range(of: "\n---", options: .backwards),
          label.index(after: first) <= last.lowerBound
        {
          let start = label.index(after: first)
          attributes[sourceOffset] = Int(span.source.location) + label[..<start].utf16.count
          label = String(label[start..<last.lowerBound])
          attributes[sourceLength] = label.utf16.count
        }
        let attributed = NSAttributedString(string: label, attributes: attributes)
        if block.kind == .table {
          let r = Int(span.row)
          let c = Int(span.column)
          while cells.count <= r { cells.append([]) }
          while cells[r].count <= c { cells[r].append(NSMutableAttributedString()) }
          cells[r][c].append(attributed)
        } else {
          result.append(attributed)
        }
      }
      if block.kind == .table, !cells.isEmpty {
        let table = MarkdownTable(
          cells: cells, width: width - 46, lineHeight: font.lineHeight, activate: activate)
        result.append(NSAttributedString(attachment: table, attributes: base))
      }
      if index < model.blocks.count - 1 { append("\n") }
    }
    return result
  }
}
