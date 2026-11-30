import UIKit

/// A TextKit attachment keeps the table in the note's vertical flow. Each column
/// takes the width of its widest cell, independently of the reader's viewport.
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
    widths = (0..<(cells.map(\.count).max() ?? 0)).map { column in
      ceil(
        cells.compactMap { row in row.indices.contains(column) ? row[column].size().width : nil }
          .max() ?? 0) + 20
    }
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
        }
        cell.layer.borderWidth = 0.5
        cell.layer.borderColor = UIColor.separator.cgColor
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
  var restorePosition: ((ReaderTextView) -> Void)?
  private var tables: [(range: NSRange, scroll: UIView, size: CGSize)] = []

  func installTables() {
    for table in tables { table.scroll.removeFromSuperview() }
    tables.removeAll()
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
      tables.append((range, scroll, attachment.bounds.size))
    }
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard bounds.width > 0, bounds.height > 0 else { return }
    if let restorePosition {
      self.restorePosition = nil
      restorePosition(self)
    }
    for table in tables {
      let glyph = layoutManager.glyphRange(
        forCharacterRange: table.range, actualCharacterRange: nil)
      let rect = layoutManager.boundingRect(forGlyphRange: glyph, in: textContainer)
      table.scroll.frame = CGRect(
        x: textContainerInset.left + rect.minX,
        y: textContainerInset.top + rect.minY, width: table.size.width, height: table.size.height)
      bringSubviewToFront(table.scroll)
    }
  }

  func containsTable(at point: CGPoint) -> Bool {
    tables.contains { $0.scroll.frame.contains(point) }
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
  override func drawText(in rect: CGRect) { super.drawText(in: rect.insetBy(dx: 10, dy: 0)) }
  @objc private func tap(_ gesture: UITapGestureRecognizer) {
    guard let text = attributedText, text.length > 0 else { return }
    let line = CTLineCreateWithAttributedString(text)
    let x = gesture.location(in: self).x - 10
    let index = CTLineGetStringIndexForPosition(line, CGPoint(x: x, y: 0))
    activate?(text, min(max(0, index), text.length - 1))
  }
}
