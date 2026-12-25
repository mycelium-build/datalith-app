import SwiftUI

enum PanelKey: Hashable {
  case style(NoteAction)
  case command(TextKey)

  static let rows: [[Self]] = [
    [.style(.plain), .style(.h1), .style(.h2), .style(.h3), .style(.h4), .style(.h5)],
    [.command(.bold), .command(.italic), .style(.strike), .style(.inlineCode), .style(.quote), .style(.codeBlock)],
    [.style(.bullet), .style(.number), .command(.addTask), .command(.indent), .command(.outdent)],
    [.style(.moveUp), .style(.moveDown), .command(.lineStart), .command(.previousWord), .command(.nextWord), .command(.lineEnd)],
  ]

  var name: String {
    switch self {
    case .command(.addTask): return text(key: .taskList)
    case .command(let key): return text(key: key)
    case .style(let action):
      switch action {
      case .plain: return text(key: .plainText)
      case .strike: return text(key: .strikethrough)
      case .inlineCode: return text(key: .inlineCode)
      case .codeBlock: return text(key: .codeBlock)
      case .quote: return text(key: .quote)
      case .bullet: return text(key: .bulletList)
      case .number: return text(key: .numberList)
      case .moveUp: return text(key: .moveLineUp)
      case .moveDown: return text(key: .moveLineDown)
      default: return text(key: .heading) + " " + String(title.dropFirst())
      }
    }
  }

  var title: String {
    switch self {
    case .command(.bold): return "B"
    case .command(.italic): return "I"
    case .command(.heading): return "H"
    case .style(.plain): return "T"
    case .style(.h1): return "H1"
    case .style(.h2): return "H2"
    case .style(.h3): return "H3"
    case .style(.h4): return "H4"
    case .style(.h5): return "H5"
    case .style(.strike): return "S"
    case .style(.number): return "1."
    default: return ""
    }
  }

  @MainActor func image(_ side: CGFloat) -> UIImage? {
    switch self {
    case .command(.indent), .command(.outdent):
      return FormatKey.indent(out: self == .command(.outdent), side: side)
    case .command(.addTask): return Pixel("todo", side).artworkImage
    case .style(.moveUp): return Pixel("arrow-up", side).artworkImage
    case .style(.moveDown): return Pixel("arrow-down", side).artworkImage
    case .command(.previousWord): return Pixel("arrow-left", side).artworkImage
    case .command(.nextWord): return Pixel("arrow-right", side).artworkImage
    case .command(.lineEnd), .command(.lineStart):
      let start = FormatKey.pixels(["x", "x  x", "x x", "xxxxxxx", "x x", "x  x", "x"], side: side)
      return self == .command(.lineStart) ? start : start.withHorizontallyFlippedOrientation()
    case .style(.bullet):
      return FormatKey.pixels(["", "x xxxxx", "", "x xxxxx", "", "x xxxxx", ""], side: side)
    case .style(.quote):
      return FormatKey.pixels(["", "xxx xxx", "xxx xxx", "  x   x", " x   x", "x   x", ""], side: side)
    case .style(.inlineCode):
      return FormatKey.pixels(["", "  x x", " x   x", "x     x", " x   x", "  x x", ""], side: side)
    case .style(.codeBlock):
      return FormatKey.pixels(["xxxxxxx", "", " x   x", "x     x", " x   x", "", "xxxxxxx"], side: side)
    default: return nil
    }
  }

  @MainActor func label(_ button: UIButton, face: Face, size: CGFloat) {
    var font = UIFont(name: face.postScriptName(bold: self != .command(.italic)), size: size)
    if self == .command(.italic), let descriptor = font?.fontDescriptor.withSymbolicTraits(.traitItalic) {
      font = UIFont(descriptor: descriptor, size: size)
    }
    button.titleLabel?.isAccessibilityElement = false
    button.titleLabel?.accessibilityElementsHidden = true
    button.titleLabel?.font = font
    button.setTitle(title, for: .normal)
    if self == .style(.strike) {
      button.setAttributedTitle(NSAttributedString(string: title, attributes: [
        .strikethroughStyle: NSUnderlineStyle.single.rawValue
      ]), for: .normal)
    }
  }
}

final class FormatPanel: UIInputView {
  private let scroll = UIScrollView()
  private var rows: [[UIButton]] = []
  private var separators: [UIView] = []
  private let height: CGFloat
  private var appearance: (Face, CGFloat)?
  private var rowHeight = Tokens.rowIos
  private var keyWidth = Tokens.rowIos
  private(set) var keys: [PanelKey: UIButton] = [:]

  init(height: CGFloat, perform: @escaping (PanelKey) -> Void) {
    self.height = height
    super.init(frame: CGRect(x: 0, y: 0, width: Tokens.measure, height: height), inputViewStyle: .keyboard)
    allowsSelfSizing = true
    addSubview(scroll)
    scroll.contentInsetAdjustmentBehavior = .never
    for group in PanelKey.rows {
      if !rows.isEmpty {
        let line = UIView()
        scroll.addSubview(line)
        separators.append(line)
      }
      rows.append(group.map { key in
        let button = UIButton(type: .custom, primaryAction: UIAction { _ in perform(key) })
        button.isAccessibilityElement = true
        button.accessibilityLabel = key.name
        keys[key] = button
        scroll.addSubview(button)
        return button
      })
    }
  }

  required init?(coder: NSCoder) { nil }

  override var intrinsicContentSize: CGSize {
    CGSize(width: UIView.noIntrinsicMetric, height: height)
  }

  override func systemLayoutSizeFitting(_ targetSize: CGSize) -> CGSize {
    CGSize(width: targetSize.width, height: height)
  }

  func configure(colors: Palette, face: Face, points: CGFloat) {
    backgroundColor = UIColor(Color(rgba: colors.surfaceBar))
    for line in separators { line.backgroundColor = UIColor(Color(rgba: colors.hairline)) }
    guard appearance?.0 != face || appearance?.1 != points else { return }
    appearance = (face, points)
    let side = max(Tokens.iconMd, (points / 7).rounded(.up) * 7)
    rowHeight = max(Tokens.rowIos, points * 1.6 + Tokens.space2)
    keyWidth = max(Tokens.rowIos, points * 1.7)
    for (key, button) in keys {
      if let image = key.image(side) {
        button.setImage(image, for: .normal)
      } else {
        key.label(button, face: face, size: points)
      }
    }
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    scroll.frame = bounds.inset(by: safeAreaInsets)
    let width = min(Tokens.measure, scroll.bounds.width)
    guard width > 0 else { return }
    let x = (scroll.bounds.width - width) / 2
    let row = max(rowHeight, scroll.bounds.height / CGFloat(rows.count))
    var y: CGFloat = 0
    for (index, group) in rows.enumerated() {
      if index > 0 {
        separators[index - 1].frame = CGRect(
          x: x + Tokens.space3, y: y, width: width - Tokens.space6, height: Tokens.borderWidth)
      }
      let columns = max(1, min(group.count, Int(width / keyWidth)))
      let cell = width / CGFloat(columns)
      for (i, button) in group.enumerated() {
        button.frame = CGRect(x: x + CGFloat(i % columns) * cell, y: y, width: cell, height: row)
        if i % columns == columns - 1 || i == group.count - 1 { y += row }
      }
    }
    scroll.contentSize = CGSize(width: scroll.bounds.width, height: y)
  }
}
