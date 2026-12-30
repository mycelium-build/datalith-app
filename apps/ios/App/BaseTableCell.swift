import SwiftUI
import UIKit

final class BaseTableCell: UICollectionViewCell {
  private let label = UILabel()
  private let vertical = UIView()
  private let horizontal = UIView()
  var activate: (() -> Void)?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isAccessibilityElement = true
    label.numberOfLines = 2
    label.isAccessibilityElement = false
    contentView.addSubview(label)
    contentView.addSubview(vertical)
    contentView.addSubview(horizontal)
    addGestureRecognizer(CellTap(target: self, action: #selector(open)))
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }

  @objc private func open() { activate?() }

  override func accessibilityActivate() -> Bool {
    guard let activate else { return false }
    activate()
    return true
  }

  // VoiceOver orders cells by their exposed frames, including a partial row
  // under the pinned titles and a partial value behind the name.
  override var accessibilityFrame: CGRect {
    get {
      guard let view = superview as? BaseTableView,
        let layout = view.collectionViewLayout as? BaseTableLayout,
        layout.sections.count >= 2 else { return super.accessibilityFrame }
      var visible = view.bounds
      if vertical.isHidden { visible.origin.x += layout.firstWidth }
      if !accessibilityTraits.contains(.header) { visible.origin.y += layout.sections[1].heading }
      let exposed = frame.intersection(visible).intersection(view.bounds)
      return exposed.isNull ? .zero : UIAccessibility.convertToScreenCoordinates(exposed, in: view)
    }
    set { super.accessibilityFrame = newValue }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let inset = vertical.isHidden ? Tokens.fib8 : Tokens.marginIos
    label.frame = bounds.inset(by: UIEdgeInsets(top: 0, left: inset, bottom: 0, right: Tokens.fib8))
    vertical.frame = CGRect(x: bounds.width - Tokens.borderWidth, y: 0, width: Tokens.borderWidth, height: bounds.height)
    horizontal.frame = CGRect(x: 0, y: bounds.height - Tokens.borderWidth, width: bounds.width, height: Tokens.borderWidth)
  }

  struct Style {
    let background = UIColor(Colors.surface)
    let line = UIColor(Colors.hairline)
    let name: [NSAttributedString.Key: Any]
    let value: [NSAttributedString.Key: Any]

    init(_ size: DynamicTypeSize) {
      func attributes(_ style: TypeStyle, _ color: Color) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = (style.points(at: size) * style.leading).rounded()
        paragraph.maximumLineHeight = paragraph.minimumLineHeight
        paragraph.lineBreakMode = .byTruncatingTail
        return [.font: style.uiFont(at: size), .paragraphStyle: paragraph, .foregroundColor: UIColor(color)]
      }
      name = attributes(.ui, Colors.text)
      value = attributes(.uiSecondary, Colors.textMuted)
    }
  }

  func show(_ text: String, column: String?, first: Bool, style: Style) {
    vertical.isHidden = !first
    contentView.backgroundColor = style.background
    vertical.backgroundColor = style.line
    horizontal.backgroundColor = style.line
    let attributes = first && column != nil ? style.name : style.value
    label.attributedText = NSAttributedString(string: text.isEmpty ? "–" : text, attributes: attributes)
    accessibilityLabel = column ?? text
    accessibilityValue = column == nil ? nil : label.text
    accessibilityTraits = column == nil ? .header : .button
    setNeedsLayout()
  }
}

// Reject travel even if the scroll view has not crossed its pan threshold yet.
// Both checks use window coordinates so movement of the pinned edges is irrelevant.
private final class CellTap: UITapGestureRecognizer {
  private var origin = CGPoint.zero
  private var began: TimeInterval = 0

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let touch = touches.first else { return }
    origin = touch.location(in: nil)
    began = touch.timestamp
    super.touchesBegan(touches, with: event)
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
    guard accepts(touches) else { state = .failed; return }
    super.touchesMoved(touches, with: event)
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
    guard accepts(touches) else { state = .failed; return }
    super.touchesEnded(touches, with: event)
  }

  private func accepts(_ touches: Set<UITouch>) -> Bool {
    guard let touch = touches.first else { return false }
    let point = touch.location(in: nil)
    return touch.timestamp - began < 0.5 && hypot(point.x - origin.x, point.y - origin.y) < 5
  }
}
