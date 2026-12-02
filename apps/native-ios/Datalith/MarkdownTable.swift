import UIKit

/// A TextKit attachment keeps the table in the note's vertical flow. Each column
/// takes at least the width of its widest cell, sharing any spare reader width.
final class MarkdownTable: NSTextAttachment {
  let cells: [[NSAttributedString]]
  let widths: [CGFloat]
  let heights: [CGFloat]
  let activate: (NSAttributedString, Int) -> Void

  init(
    cells: [[NSAttributedString]], width: CGFloat, lineHeight: CGFloat,
    activate: @escaping (NSAttributedString, Int) -> Void
  ) {
    self.cells = cells
    self.activate = activate
    let intrinsic = (0..<(cells.map(\.count).max() ?? 0)).map { column in
      ceil(
        cells.compactMap { row in row.indices.contains(column) ? row[column].size().width : nil }
          .max() ?? 0) + 20
    }
    let extra = max(0, width - intrinsic.reduce(0, +)) / CGFloat(max(1, intrinsic.count))
    widths = intrinsic.map { $0 + extra }
    heights = cells.map { ceil(max(lineHeight, $0.map { $0.size().height }.max() ?? 0)) + 12 }
    super.init(data: nil, ofType: nil)
    image = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).image { _ in }
    bounds = CGRect(
      x: 0, y: 0, width: max(1, min(width, widths.reduce(0, +))), height: heights.reduce(0, +))
  }
  required init?(coder: NSCoder) { nil }

  func makeScrollView() -> UIScrollView {
    let scroll = UIScrollView(frame: self.bounds)
    scroll.bounces = false
    scroll.isDirectionalLockEnabled = true
    scroll.accessibilityIdentifier = "markdownTable"
    var y: CGFloat = 0
    for (r, row) in self.cells.enumerated() {
      var x: CGFloat = 0
      for (c, width) in self.widths.enumerated() {
        let cell = TableCell(frame: CGRect(x: x, y: y, width: width, height: self.heights[r]))
        if row.indices.contains(c) {
          cell.attributedText = row[c]
          cell.activate = self.activate
          cell.installAccessibility()
        }
        cell.layer.borderWidth = 0.5
        cell.layer.borderColor = Theme.ui("border", fallback: .separator).resolvedColor(with: scroll.traitCollection).cgColor
        scroll.addSubview(cell)
        x += width
      }
      y += self.heights[r]
    }
    scroll.contentSize = CGSize(width: self.widths.reduce(0, +), height: y)
    return scroll
  }
}

final class ReaderTextView: UITextView {
  var restoredOffset: CGFloat?
  private var overlays: [(range: NSRange, view: UIView, size: CGSize?)] = []

  // A point offset alone changes the first visible passage when the pane width changes.
  private var scrollAnchor: (character: Int, lineOffset: CGFloat, width: CGFloat)?

  func rememberTopLine() {
    let point = CGPoint(x: textContainer.lineFragmentPadding, y: contentOffset.y - textContainerInset.top)
    let glyph = layoutManager.glyphIndex(for: point, in: textContainer)
    guard glyph < layoutManager.numberOfGlyphs else { return }
    let line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
    scrollAnchor = (layoutManager.characterIndexForGlyph(at: glyph), point.y - line.minY, bounds.width)
  }

  func clearTopLine() { scrollAnchor = nil }

  func installAttachments(activate: @escaping (Int) -> Void) {
    for overlay in overlays { overlay.view.removeFromSuperview() }
    overlays.removeAll()
    attributedText.enumerateAttribute(
      .attachment, in: NSRange(location: 0, length: attributedText.length)
    ) {
      attachment, range, _ in
      guard let attachment = attachment as? NSTextAttachment else { return }
      let scroll: UIView
      if let table = attachment as? MarkdownTable {
        scroll = table.makeScrollView()
      } else if let card = attachment as? PropertyAttachment {
        scroll = card.card
      } else {
        return
      }
      addSubview(scroll)
      overlays.append((range, scroll, attachment.bounds.size))
    }
    attributedText.enumerateAttribute(
      readerAccessibilityLabel, in: NSRange(location: 0, length: attributedText.length)
    ) { value, range, _ in
      guard let label = value as? String else { return }
      let element = ReaderAccessibilityView()
      let image = attributedText.attribute(inertImage, at: range.location, effectiveRange: nil) != nil
      element.isAccessibilityElement = true
      element.accessibilityLabel = label
      element.accessibilityTraits = image ? .image : .button
      if !image { element.activate = { activate(range.location) } }
      addSubview(element)
      overlays.append((range, element, nil))
    }
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard bounds.width > 0, bounds.height > 0 else { return }
    if let restoredOffset, window != nil, !isTracking, !isDecelerating {
      layoutManager.ensureLayout(for: textContainer)
      var offset = restoredOffset
      if let anchor = scrollAnchor, anchor.width != bounds.width, anchor.character < textStorage.length {
        let glyph = layoutManager.glyphIndexForCharacter(at: anchor.character)
        let line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        offset = textContainerInset.top + line.minY + anchor.lineOffset
      }
      let target = min(max(0, contentSize.height - bounds.height), max(0, offset))
      if abs(contentOffset.y - target) > 0.1 { contentOffset.y = target }
    }
    for overlay in overlays {
      let glyph = layoutManager.glyphRange(
        forCharacterRange: overlay.range, actualCharacterRange: nil)
      let rect = layoutManager.boundingRect(forGlyphRange: glyph, in: textContainer)
      let size = overlay.size ?? rect.size
      overlay.view.frame = CGRect(
        x: textContainerInset.left + rect.minX,
        y: textContainerInset.top + rect.minY, width: size.width, height: size.height)
      bringSubviewToFront(overlay.view)
    }
  }

  func containsTable(at point: CGPoint) -> Bool {
    overlays.contains { $0.size != nil && $0.view.frame.contains(point) }
  }
}

/// TextKit draws these inline runs. Keep direct touches in its selection and tap recognizers.
private final class ReaderAccessibilityView: UIView {
  var activate: (() -> Void)?
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { false }
  override func accessibilityActivate() -> Bool {
    guard let activate else { return false }
    activate()
    return true
  }
}

private final class TableCell: UILabel {
  var activate: ((NSAttributedString, Int) -> Void)?
  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = true
    addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap(_:))))
  }
  required init?(coder: NSCoder) { nil }
  func installAccessibility() {
    guard let text = attributedText, text.length > 0 else { return }
    let line = CTLineCreateWithAttributedString(text)
    var elements: [UIAccessibilityElement] = []
    let full = NSRange(location: 0, length: text.length)
    text.enumerateAttributes(in: full) { attributes, range, _ in
      let element = TableAccessibilityElement(accessibilityContainer: self)
      element.accessibilityLabel = attributes[readerAccessibilityLabel] as? String
        ?? text.attributedSubstring(from: range).string
      if attributes[inertImage] != nil {
        element.accessibilityTraits = .image
      } else if attributes[readerAccessibilityLabel] != nil || attributes[.link] != nil {
        element.accessibilityTraits = attributes[.link] == nil ? .button : .link
        element.activate = { [weak self] in self?.activate?(text, range.location) }
      } else {
        element.accessibilityTraits = .staticText
      }
      let start = CTLineGetOffsetForStringIndex(line, range.location, nil)
      let end = CTLineGetOffsetForStringIndex(line, NSMaxRange(range), nil)
      element.accessibilityFrameInContainerSpace = CGRect(
        x: 10 + min(start, end), y: 0, width: max(1, abs(end - start)), height: bounds.height)
      elements.append(element)
    }
    guard elements.contains(where: { $0.accessibilityTraits != .staticText }) else { return }
    isAccessibilityElement = false
    accessibilityElements = elements
  }

  override func drawText(in rect: CGRect) { super.drawText(in: rect.insetBy(dx: 10, dy: 0)) }
  @objc private func tap(_ gesture: UITapGestureRecognizer) {
    guard let text = attributedText, text.length > 0 else { return }
    let line = CTLineCreateWithAttributedString(text)
    let x = gesture.location(in: self).x - 10
    let index = CTLineGetStringIndexForPosition(line, CGPoint(x: x, y: 0))
    activate?(text, min(max(0, index), text.length - 1))
  }
}

private final class TableAccessibilityElement: UIAccessibilityElement {
  var activate: (() -> Void)?
  override func accessibilityActivate() -> Bool {
    guard let activate else { return super.accessibilityActivate() }
    activate()
    return true
  }
}
