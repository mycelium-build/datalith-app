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
    init(_ model: AppModel) { self.model = model }

    @MainActor @objc func tapped(_ recognizer: UITapGestureRecognizer) {
      guard let view = recognizer.view as? UITextView, view.selectedRange.length == 0 else {
        return
      }
      if view.attributedText.length == 0 {
        model.beginEditing(at: 0)
        return
      }
      let point = recognizer.location(in: view)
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
        model.beginEditing(at: start + min(length, max(0, offset - run.location)))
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

  func makeUIView(context: Context) -> UITextView {
    let view = UITextView(usingTextLayoutManager: true)
    view.isEditable = false
    view.isSelectable = true
    view.backgroundColor = .clear
    view.alwaysBounceVertical = true
    view.contentInsetAdjustmentBehavior = .never
    view.textContainerInset = UIEdgeInsets(top: 18, left: 18, bottom: 24, right: 18)
    view.accessibilityIdentifier = "noteReader"
    view.accessibilityLabel = model.title
    view.accessibilityCustomActions = [
      UIAccessibilityCustomAction(name: "Edit note") { _ in
        model.beginEditing(at: 0)
        return true
      }
    ]
    view.linkTextAttributes = [
      .foregroundColor: Theme.ui("accent.background", fallback: .link),
      .underlineStyle: NSUnderlineStyle.single.rawValue,
    ]
    view.delegate = context.coordinator
    view.addGestureRecognizer(
      UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tapped)))
    return view
  }

  func updateUIView(_ view: UITextView, context: Context) {
    let c = context.coordinator
    guard
      c.lastSource != model.source || c.lastSize != size || c.imageCount != images.count
        || c.width != width
    else { return }
    c.lastSource = model.source
    c.lastSize = size
    c.imageCount = images.count
    c.width = width
    view.attributedText = richText(traits: view.traitCollection)
    let offset = model.readerOffset
    if offset > 0 {
      DispatchQueue.main.async { view.setContentOffset(CGPoint(x: 0, y: offset), animated: false) }
    }
  }

  private func richText(traits: UITraitCollection) -> NSAttributedString {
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
      var lastCell: (UInt32, UInt32)?
      for span in block.spans {
        if block.kind == .table {
          if let cell = lastCell {
            if cell.0 != span.row {
              append("\n")
            } else if cell.1 != span.column {
              append("   │   ")
            }
          }
          lastCell = (span.row, span.column)
        }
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
        result.append(NSAttributedString(string: label, attributes: attributes))
      }
      if index < model.blocks.count - 1 { append("\n") }
    }
    return result
  }
}
