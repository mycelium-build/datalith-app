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
let inertImage = NSAttributedString.Key("DatalithImage")
let readerAccessibilityLabel = NSAttributedString.Key("DatalithAccessibilityLabel")
let linkTarget = NSAttributedString.Key("DatalithTarget")

struct NoteReader: View {
  let model: AppModel
  @State private var images: [String: UIImage] = [:]
  @State private var unresolved: Set<String> = []
  @State private var revision = 0
  private struct Resources: Equatable {
    let source: String?
    let catalog: Int
  }
  var body: some View {
    GeometryReader { geo in
      ReadingText(
        images: images, unresolved: unresolved, revision: revision, width: geo.size.width,
        model: model)
    }
    .task(id: Resources(source: model.editing ? nil : model.source, catalog: model.catalogRevision)) {
      guard !model.editing, let file = model.path, let service = model.service else { return }
      let loaded = await service.images(in: model.blocks, note: file)
      let missing = await service.unresolvedLinks(in: model.blocks, note: file)
      if !Task.isCancelled {
        if images.keys != loaded.keys || !loaded.isEmpty || missing != unresolved {
          images = loaded
          unresolved = missing
          revision += 1
        }
      }
    }
  }
}

private struct ReadingText: UIViewRepresentable {
  let images: [String: UIImage]
  let unresolved: Set<String>
  let revision: Int
  let width: CGFloat
  let model: AppModel
  @Environment(\.dynamicTypeSize) private var size

  @Environment(\.themeRevision) private var appearance
  @Environment(\.colorScheme) private var scheme

  final class Coordinator: NSObject, UITextViewDelegate {
    let model: AppModel
    var lastSource: String?
    var lastScheme: ColorScheme?
    var lastSize: DynamicTypeSize?
    var revision = -1
    var appearance = -1
    var width: CGFloat = 0
    let path: String?
    init(_ model: AppModel) {
      self.model = model
      self.path = model.path
    }

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
      (scrollView as? ReaderTextView)?.restoredOffset = nil
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
      if model.path == path, !model.editing,
        scrollView.isDragging || scrollView.isDecelerating
      {
        (scrollView as? ReaderTextView)?.rememberTopLine()
        model.readerOffset = scrollView.contentOffset.y
      }
    }

    @MainActor @objc func tapped(_ recognizer: UITapGestureRecognizer) {
      guard let view = recognizer.view as? ReaderTextView,
        let hit = hit(in: view, at: recognizer.location(in: view))
      else { return }
      let (position, index) = hit
      let offset = view.offset(from: view.beginningOfDocument, to: position)
      var run = NSRange()
      let attributes = view.attributedText.attributes(at: index, effectiveRange: &run)
      if attributes[inertImage] != nil { return }
      if recognizer.numberOfTapsRequired == 1 {
        if let target = attributes[linkTarget] as? String { activate(target) }
      } else if let start = attributes[sourceOffset] as? Int {
        let length = attributes[sourceLength] as? Int ?? run.length
        model.readerOffset = view.contentOffset.y
        model.beginEditing(
          at: start + min(length, max(0, offset - run.location)),
          viewportY: view.caretRect(for: position).minY - view.bounds.minY)
      }
    }

    @MainActor func hit(in view: ReaderTextView, at point: CGPoint) -> (UITextPosition, Int)? {
      guard !view.containsTable(at: point),
        let position = view.closestPosition(to: point)
      else { return nil }
      let containerPoint = CGPoint(x: point.x - view.textContainerInset.left,
                                   y: point.y - view.textContainerInset.top)
      let manager = view.layoutManager
      let glyph = manager.glyphIndex(for: containerPoint, in: view.textContainer)
      guard glyph < manager.numberOfGlyphs,
        manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1),
                             in: view.textContainer).contains(containerPoint)
      else { return nil }
      return (position, manager.characterIndexForGlyph(at: glyph))
    }

    @MainActor func activate(_ target: String) {
      if let url = URL(string: target),
        ["https", "http", "mailto", "tel", "sms"].contains(url.scheme?.lowercased() ?? "")
      {
        if ["https", "http"].contains(url.scheme?.lowercased() ?? "") {
          model.safariURL = url
        } else {
          UIApplication.shared.open(url)
        }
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
    view.delegate = context.coordinator
    view.installReaderTaps(writable: model.writable, target: context.coordinator,
                           action: #selector(Coordinator.tapped)) { [weak view, weak coordinator = context.coordinator] point in
      guard let view, let (_, index) = coordinator?.hit(in: view, at: point) else { return nil }
      let attributes = view.attributedText.attributes(at: index, effectiveRange: nil)
      guard attributes[inertImage] == nil else { return nil }
      return attributes[linkTarget] != nil
    }
    return view
  }

  func updateUIView(_ view: ReaderTextView, context: Context) {
    // The reader stays mounted to preserve its scroll position.
    let selectable = !model.editing
    if view.isSelectable != selectable { view.isSelectable = selectable }
    guard !model.editing else { return }
    let c = context.coordinator
    guard
      c.lastSource != model.source || c.lastScheme != scheme || c.lastSize != size || c.revision != revision
        || c.width != width || c.appearance != appearance
    else { return }
    c.appearance = appearance
    view.linkTextAttributes = [.foregroundColor: Theme.link, .underlineStyle: NSUnderlineStyle.single.rawValue]
    if c.lastSource != model.source { view.clearTopLine() }
    c.lastSource = model.source
    c.lastScheme = scheme
    c.lastSize = size
    c.revision = revision
    c.width = width
    view.attributedText = richText(
      traits: view.traitCollection,
      edit: { [weak view] offset in
        model.readerOffset = view?.contentOffset.y
        model.beginEditing(at: offset)
      }, follow: { [weak c] in c?.activate($0) }
    ) {
      [weak view, weak c] text, index, taps in
      guard text.attribute(inertImage, at: index, effectiveRange: nil) == nil else { return }
      if taps == 1 {
        if let target = text.attribute(linkTarget, at: index, effectiveRange: nil) as? String { c?.activate(target) }
      } else {
        var run = NSRange()
        if let source = text.attribute(sourceOffset, at: index, effectiveRange: &run) as? Int {
          c?.model.readerOffset = view?.contentOffset.y
          c?.model.beginEditing(at: source + index - run.location)
        }
      }
    }
    view.installAttachments { [weak view, weak c] index in
      guard let view, let c else { return }
      let attributes = view.attributedText.attributes(at: index, effectiveRange: nil)
      if let target = attributes[linkTarget] as? String {
        c.activate(target)
      }
    }
    view.restoredOffset = model.readerOffset
    view.setNeedsLayout()
  }

  private func richText(
    traits: UITraitCollection, edit: @escaping (Int) -> Void, follow: @escaping (String) -> Void,
    activate: @escaping (NSAttributedString, Int, Int) -> Void
  ) -> NSAttributedString {
    let result = NSMutableAttributedString()
    let ink = Theme.ui("foreground", fallback: .label)
    let muted = Theme.ui("muted.foreground", fallback: .secondaryLabel)
    let body = ThemeFonts.ui(.reading, traits: traits)
    if model.source.isEmpty || model.documentKind != .note {
      let empty = model.source.isEmpty
      return NSAttributedString(
        string: empty ? (model.writable ? "Double-tap to write" : "") : model.source,
        attributes: [
          .font: model.documentKind == .note
            ? body : ThemeFonts.ui(.code, traits: traits),
          .foregroundColor: empty ? muted : ink, sourceOffset: 0,
          sourceLength: model.source.utf16.count,
        ])
    }
    for (index, block) in model.blocks.enumerated() {
      let paragraph = NSMutableParagraphStyle()
      paragraph.paragraphSpacing = block.kind == .frontmatter ? 3 : block.kind == .listItem ? 4 : 12
      paragraph.lineHeightMultiple = 1.2
      paragraph.firstLineHeadIndent =
        CGFloat(block.quoteDepth) * 12 + (block.kind == .listItem ? CGFloat(block.level) * 14 : 0)
      paragraph.headIndent = paragraph.firstLineHeadIndent + (block.kind == .listItem ? 18 : 0)
      let style: UIFont.TextStyle =
        switch block.kind {
        case .heading: block.level == 1 ? .title1 : block.level == 2 ? .title2 : .headline
        case .frontmatter: .footnote
        default: .body
        }
      let font = ThemeFonts.ui(block.kind == .heading ? .headings : block.kind == .code ? .code : .reading,
                               style, traits: traits)
      let base: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: block.kind == .frontmatter || block.quoteDepth > 0 ? muted : ink,
        .paragraphStyle: paragraph, sourceOffset: Int(block.source.location), sourceLength: 0,
      ]
      func append(_ text: String) {
        result.append(NSAttributedString(string: text, attributes: base))
      }
      if block.kind == .frontmatter {
        let card = PropertyAttachment(
          block: block, width: max(1, width - 46), bodySize: body.pointSize,
          unresolved: unresolved, writable: model.writable, edit: edit, follow: follow)
        result.append(NSAttributedString(attachment: card, attributes: base))
        if index < model.blocks.count - 1 { append("\n") }
        continue
      }
      if block.quoteDepth > 0 { append("▏") }
      if block.kind == .listItem {
        if let checked = block.task {
          let box = NSTextAttachment()
          let image = Theme.checkbox(checked, size: font.pointSize, traits: traits)
          box.image = image
          // The image's own size, snapped to pixels: never resampled.
          box.bounds = CGRect(origin: CGPoint(x: 0, y: -2), size: image.size)
          var attributes = base
          attributes[readerAccessibilityLabel] = checked ? "Checked" : "Unchecked"
          result.append(NSAttributedString(attachment: box, attributes: attributes))
          append("  ")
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
          ? ThemeFonts.ui(.code, style, traits: traits) : font
        if span.bold { face = face.withTraits(.traitBold) }
        if span.italic { face = face.withTraits(.traitItalic) }
        attributes[.font] = face
        attributes[sourceOffset] = Int(span.source.location)
        attributes[sourceLength] = Int(span.source.length)
        if span.code { attributes[.backgroundColor] = Theme.ui("muted.background", fallback: .secondarySystemFill) }
        if !span.image, let target = span.target {
          attributes[linkTarget] = target
          if unresolved.contains(target) {
            attributes[readerAccessibilityLabel] = span.text
            attributes[.foregroundColor] = muted
            attributes[.underlineStyle] =
              NSUnderlineStyle.patternDash.rawValue | NSUnderlineStyle.single.rawValue
          } else {
            attributes[.link] = URL(string: "datalith-link:open")
          }
        }
        var label = span.text.isEmpty && span.image ? span.target ?? "" : span.text
        if span.image, let key = span.target, let image = images[key] {
          let attachment = NSTextAttachment()
          let w = min(image.size.width, max(1, width - 48))
          attachment.image = image
          attachment.bounds = CGRect(
            x: 0, y: 0, width: w, height: w * image.size.height / max(1, image.size.width))
          attributes[.attachment] = attachment
          label = "\u{fffc}"
        }
        if span.image {
          attributes[inertImage] = true
          attributes[readerAccessibilityLabel] = span.text.isEmpty ? span.target?.filename : span.text
          if attributes[.attachment] == nil {
            label = span.target ?? span.text
            attributes[.foregroundColor] = muted
            attributes[.backgroundColor] = Theme.ui(
              "muted.background", fallback: .secondarySystemFill)
          }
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
          cells: cells, width: width - 46, lineHeight: font.lineHeight, writable: model.writable, activate: activate)
        result.append(NSAttributedString(attachment: table, attributes: base))
      }
      if index < model.blocks.count - 1 { append("\n") }
    }
    return result
  }
}
