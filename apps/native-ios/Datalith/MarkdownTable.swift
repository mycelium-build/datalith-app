import SwiftUI
import UIKit

/// A table in the note's flow: hairline cells, each column at least as wide as its widest cell,
/// sharing any spare width; a wide table scrolls inside itself.
final class ReaderTable: NSTextAttachment {
  let cells: [[NSAttributedString]]
  let widths: [CGFloat]
  let heights: [CGFloat]
  let taps: ReaderTaps

  @MainActor init(cells: [[NSAttributedString]], width: CGFloat, lineHeight: CGFloat, taps: ReaderTaps) {
    self.cells = cells
    self.taps = taps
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

  @MainActor func makeScrollView() -> UIScrollView {
    let scroll = UIScrollView(frame: bounds)
    scroll.bounces = false
    scroll.isDirectionalLockEnabled = true
    scroll.accessibilityIdentifier = "reader.table"
    var y: CGFloat = 0
    for (r, row) in cells.enumerated() {
      var x: CGFloat = 0
      for (c, width) in widths.enumerated() {
        let cell = TableCell(frame: CGRect(x: x, y: y, width: width, height: heights[r]))
        if row.indices.contains(c) {
          cell.attributedText = row[c]
          cell.taps = taps
          cell.installTaps()
          cell.installAccessibility()
        }
        cell.layer.borderWidth = 0.5
        cell.layer.borderColor = Theme.borderUI
          .resolvedColor(with: scroll.traitCollection).cgColor
        scroll.addSubview(cell)
        x += width
      }
      y += heights[r]
    }
    scroll.contentSize = CGSize(width: widths.reduce(0, +), height: y)
    return scroll
  }
}

final class TableCell: UILabel {
  var taps: ReaderTaps?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = true
  }
  required init?(coder: NSCoder) { nil }

  func installAccessibility() {
    guard let text = attributedText, text.length > 0, let taps else { return }
    let line = CTLineCreateWithAttributedString(text)
    var elements: [UIAccessibilityElement] = []
    text.enumerateAttributes(in: NSRange(location: 0, length: text.length)) { attributes, range, _ in
      let element = TableAccessibilityElement(accessibilityContainer: self)
      element.accessibilityLabel = text.attributedSubstring(from: range).string
      if attributes[.link] != nil {
        element.accessibilityTraits = .link
        element.activate = { taps.tapped(text, range.location, count: 1) }
      } else {
        element.accessibilityTraits = .staticText
      }
      let start = CTLineGetOffsetForStringIndex(line, range.location, nil)
      let end = CTLineGetOffsetForStringIndex(line, NSMaxRange(range), nil)
      element.accessibilityFrameInContainerSpace = CGRect(
        x: 10 + min(start, end), y: 0, width: max(1, abs(end - start)), height: bounds.height)
      elements.append(element)
    }
    guard elements.contains(where: { $0.accessibilityTraits == .link }) else { return }
    isAccessibilityElement = false
    accessibilityElements = elements
  }

  override func drawText(in rect: CGRect) { super.drawText(in: rect.insetBy(dx: 10, dy: 0)) }

  func installTaps() {
    guard let taps else { return }
    installReaderTaps(editable: taps.editable, target: self, action: #selector(tap(_:))) {
      [weak self] point in
      guard let self, let text = attributedText, let index = index(at: point) else { return false }
      return taps.actionable(text, index)
    }
    let hold = UILongPressGestureRecognizer(target: self, action: #selector(hold(_:)))
    addGestureRecognizer(hold)
  }

  private func index(at point: CGPoint) -> Int? {
    guard let text = attributedText, text.length > 0 else { return nil }
    let line = CTLineCreateWithAttributedString(text)
    let x = point.x - 10
    guard x >= 0, x < CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil)) else { return nil }
    return min(max(0, CTLineGetStringIndexForPosition(line, CGPoint(x: x, y: 0))), text.length - 1)
  }

  @objc private func tap(_ gesture: UITapGestureRecognizer) {
    guard let text = attributedText, let index = index(at: gesture.location(in: self)) else {
      return
    }
    taps?.tapped(text, index, count: gesture.numberOfTapsRequired)
  }

  @objc private func hold(_ gesture: UILongPressGestureRecognizer) {
    guard gesture.state == .began, let text = attributedText,
      let index = index(at: gesture.location(in: self))
    else { return }
    if taps?.longPressed(text, index) == true {
      UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }
  }
}

final class TableAccessibilityElement: UIAccessibilityElement {
  var activate: (() -> Void)?
  override func accessibilityActivate() -> Bool {
    guard let activate else { return super.accessibilityActivate() }
    activate()
    return true
  }
}
