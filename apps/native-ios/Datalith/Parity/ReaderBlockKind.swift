import SwiftUI
import UIKit

// The registry of ReaderBlockKind (architecture §12.7): how each kind of block of a note in
// reading is drawn, and what a tap on it reports. A new kind fails this build until it is drawn.
//
// The note is one selectable text view, so a long press on text selects it and offers Copy. Taps
// (spec §5.13): one tap on a link, a checkbox or an image reports where it landed and the core
// follows the link, toggles the task or shows the image; two taps anywhere else report a count of
// 2 and the core edits there. A long press on a link is reported (ReaderLongPressed: the core opens
// the link sheet); anywhere else it is the text view's selection.

/// The note's text: the caption, the properties card, every block and the placeholder.
@MainActor struct ReaderText {
  let view: DocumentView
  let reader: ReaderView
  /// The images of the vault loaded so far, by file.
  let images: [String: UIImage]
  let width: CGFloat
  let traits: UITraitCollection
  let taps: ReaderTaps

  private var ink: UIColor { Theme.inkUI }
  private var muted: UIColor { Theme.mutedUI }

  func build() -> NSAttributedString {
    let result = NSMutableAttributedString()
    let body = ThemeFonts.ui(.reading, traits: traits)
    caption(into: result)
    if !reader.properties.isEmpty || reader.propertiesError != nil {
      let card = PropertiesAttachment(
        reader: reader, width: max(1, width - 46),
        font: ThemeFonts.ui(.reading, .footnote, traits: traits),
        codeFont: ThemeFonts.ui(.code, .footnote, traits: traits),
        stacked: traits.preferredContentSizeCategory.isAccessibilityCategory,
        dispatch: taps.dispatch)
      let paragraph = NSMutableParagraphStyle()
      paragraph.paragraphSpacing = 12
      result.append(NSAttributedString(attachment: card, attributes: [.paragraphStyle: paragraph]))
      result.append(NSAttributedString(string: "\n", attributes: [.font: body]))
    }
    for (index, block) in reader.blocks.enumerated() {
      result.append(self.block(block))
      if index < reader.blocks.count - 1 {
        result.append(NSAttributedString(string: "\n", attributes: base(block)))
      }
    }
    if let placeholder = reader.placeholder {
      let paragraph = NSMutableParagraphStyle()
      paragraph.alignment = .center
      paragraph.paragraphSpacingBefore = 24
      result.append(
        NSAttributedString(
          string: placeholder,
          attributes: [
            .font: body, .foregroundColor: muted, .paragraphStyle: paragraph, .readerBlock: 0,
            .readerSource: 0, .readerSourceEnd: 0,
          ]))
    }
    return result
  }

  /// The folder the file is in and the read-only chip, small and muted above the note.
  private func caption(into result: NSMutableAttributedString) {
    let crumbs = view.caption?.split(separator: "/").joined(separator: " › ")
    guard crumbs != nil || view.readOnly != nil else { return }
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = .center
    paragraph.paragraphSpacing = 10
    let font = ThemeFonts.ui(.interface, .footnote, traits: traits)
    let attributes: [NSAttributedString.Key: Any] = [
      .font: font, .foregroundColor: muted, .paragraphStyle: paragraph,
    ]
    if let crumbs { result.append(NSAttributedString(string: crumbs, attributes: attributes)) }
    if let chip = view.readOnly {
      if crumbs != nil { result.append(NSAttributedString(string: "   ", attributes: attributes)) }
      var chipped = attributes
      chipped[.backgroundColor] = Theme.borderUI
      result.append(NSAttributedString(string: "\u{2002}\(chip)\u{2002}", attributes: chipped))
    }
    result.append(NSAttributedString(string: "\n", attributes: attributes))
  }

  /// The text style of a block: headings in the headings font, as on the desktop.
  private func style(_ block: ReaderBlock) -> (UIFont, UIFont.TextStyle) {
    let style: UIFont.TextStyle
    let role: FontRole
    var percent: UInt16 = 100
    switch block.kind {
    case .heading:
      // The body size scaled by the theme's heading scale (`ThemeView.headingScale`).
      (style, role) = (.body, .headings)
      percent = ThemeFonts.headingPercent(Int(block.level))
    case .paragraph:
      (style, role) = (.body, .reading)
    case .listItem:
      (style, role) = (.body, .reading)
    case .code:
      (style, role) = (.callout, .code)
    case .rule:
      (style, role) = (.body, .reading)
    case .table:
      (style, role) = (.body, .reading)
    case .image:
      (style, role) = (.body, .reading)
    }
    return (ThemeFonts.ui(role, style, percent: percent, traits: traits), style)
  }

  /// What every run of `block` carries: its font, colour, paragraph and where it sits.
  private func base(_ block: ReaderBlock) -> [NSAttributedString.Key: Any] {
    let paragraph = NSMutableParagraphStyle()
    paragraph.paragraphSpacing = block.kind == .listItem ? 4 : 12
    paragraph.lineHeightMultiple = 1.2
    paragraph.firstLineHeadIndent =
      CGFloat(block.quoteDepth) * 12 + (block.kind == .listItem ? CGFloat(block.level) * 16 : 0)
    paragraph.headIndent = paragraph.firstLineHeadIndent + markerWidth(block)
    return [
      .font: style(block).0, .foregroundColor: block.quoteDepth > 0 ? muted : ink,
      .paragraphStyle: paragraph, .readerBlock: Int(block.id),
      .readerSource: Int(block.sourceStart), .readerSourceEnd: Int(block.sourceStart),
    ]
  }

  /// A span's run: its role's look and where it sits in the source.
  private func run(_ block: ReaderBlock, _ at: Int, _ span: ReaderSpan) -> NSAttributedString {
    var attributes = base(block)
    let (font, style) = self.style(block)
    attributes.merge(span.attributes(font: font, style: style, traits: traits)) { $1 }
    if block.kind == .heading { attributes[.font] = (attributes[.font] as? UIFont)?.withTraits(.traitBold) }
    attributes[.readerSpan] = at
    attributes[.readerSource] = Int(span.sourceStart)
    attributes[.readerSourceEnd] = Int(span.sourceEnd)
    if span.role.followable {
      // A text item the text view offers: a tap follows it, a long press opens the core's sheet.
      attributes[.link] = URL(string: "datalith-reader:\(block.id)/\(at)")
    }
    return NSAttributedString(string: span.text, attributes: attributes)
  }

  /// One block, drawn by its kind.
  private func block(_ block: ReaderBlock) -> NSAttributedString {
    let result = NSMutableAttributedString()
    let base = base(block)
    if block.quoteDepth > 0 {
      result.append(
        NSAttributedString(
          string: String(repeating: "▏", count: Int(block.quoteDepth)), attributes: base))
    }
    switch block.kind {
    case .heading:
      result.append(runs(block, base))
    case .paragraph:
      result.append(runs(block, base))
    case .listItem:
      result.append(marker(block, base))
      result.append(runs(block, base))
    case .code:
      var code = base
      code[.backgroundColor] = Theme.mutedSurfaceUI
      for (at, span) in block.spans.enumerated() {
        let line = NSMutableAttributedString(attributedString: run(block, at, span))
        line.addAttributes(
          [.backgroundColor: code[.backgroundColor] as Any, .font: style(block).0],
          range: NSRange(location: 0, length: line.length))
        result.append(line)
      }
    case .rule:
      let side = max(1, width - 46)
      let line = NSTextAttachment()
      let color = Theme.borderUI.resolvedColor(with: traits)
      line.image = UIGraphicsImageRenderer(size: CGSize(width: side, height: 1)).image { context in
        color.setFill()
        context.fill(CGRect(x: 0, y: 0, width: side, height: 1))
      }
      line.bounds = CGRect(x: 0, y: 4, width: side, height: 1)
      result.append(NSAttributedString(attachment: line, attributes: base))
    case .table:
      var cells: [[NSMutableAttributedString]] = []
      for (at, span) in block.spans.enumerated() {
        let row = Int(span.row)
        let column = Int(span.column)
        while cells.count <= row { cells.append([]) }
        while cells[row].count <= column { cells[row].append(NSMutableAttributedString()) }
        let cell = NSMutableAttributedString(attributedString: run(block, at, span))
        // A blank cell (`| | Planned |`) is an empty span: it keeps its place, with no font to read.
        if row == 0, cell.length > 0,
          let font = cell.attribute(.font, at: 0, effectiveRange: nil) as? UIFont
        {
          cell.addAttribute(.font, value: font.withTraits(.traitBold), range: NSRange(location: 0, length: cell.length))
        }
        cells[row][column].append(cell)
      }
      if !cells.isEmpty {
        let table = ReaderTable(
          cells: cells, width: width - 46, lineHeight: style(block).0.lineHeight, taps: taps)
        result.append(NSAttributedString(attachment: table, attributes: base))
      }
    case .image:
      result.append(runs(block, base))
    }
    return result
  }

  /// The spans of a block of text, with the images it holds drawn where they sit: an image
  /// inside a paragraph of text is drawn, not dropped.
  private func runs(_ block: ReaderBlock, _ base: [NSAttributedString.Key: Any])
    -> NSAttributedString
  {
    let result = NSMutableAttributedString()
    for (at, span) in block.spans.enumerated() {
      result.append(span.role == .image ? picture(block, at, span, base) : run(block, at, span))
    }
    return result
  }

  /// How far a list item's marker pushes its first line: its wrapped lines start there too.
  private func markerWidth(_ block: ReaderBlock) -> CGFloat {
    guard block.kind == .listItem else { return 0 }
    let font = style(block).0
    let gap = ("  " as NSString).size(withAttributes: [.font: font]).width
    if block.task != nil {
      return Theme.checkbox(false, size: font.pointSize, traits: traits).size.width + gap
    }
    let marker = block.number.map { "\($0).  " } ?? "•  "
    return ceil((marker as NSString).size(withAttributes: [.font: font]).width)
  }

  /// A list item's checkbox (a task), number or bullet.
  private func marker(_ block: ReaderBlock, _ base: [NSAttributedString.Key: Any])
    -> NSAttributedString
  {
    let result = NSMutableAttributedString()
    if let checked = block.task {
      let font = style(block).0
      let box = NSTextAttachment()
      let image = Theme.checkbox(checked, size: font.pointSize, traits: traits)
      box.image = image
      // The image's own size, snapped to pixels: never resampled.
      box.bounds = CGRect(origin: CGPoint(x: 0, y: -2), size: image.size)
      var attributes = base
      attributes[.readerTask] = Int(block.id)
      attributes[.readerLabel] = block.spans.map(\.text).joined()
      result.append(NSAttributedString(attachment: box, attributes: attributes))
      result.append(NSAttributedString(string: "  ", attributes: base))
    } else if let number = block.number {
      var attributes = base
      attributes[.foregroundColor] = muted
      result.append(NSAttributedString(string: "\(number).  ", attributes: attributes))
    } else {
      var attributes = base
      attributes[.foregroundColor] = muted
      result.append(NSAttributedString(string: "•  ", attributes: attributes))
    }
    return result
  }

  /// An image of the vault at its natural size up to the text's width, or its alternative text
  /// while it loads, or when it is no file of the vault or cannot be read.
  private func picture(
    _ block: ReaderBlock, _ at: Int, _ span: ReaderSpan, _ base: [NSAttributedString.Key: Any]
  ) -> NSAttributedString {
    var attributes = base
    attributes[.readerSpan] = at
    attributes[.readerSource] = Int(span.sourceStart)
    attributes[.readerSourceEnd] = Int(span.sourceEnd)
    attributes[.readerLabel] = span.text.isEmpty ? (span.file ?? "") : span.text
    if span.file != nil { attributes[.readerImage] = at }
    if let file = span.file, let image = images[file] {
      let attachment = NSTextAttachment()
      let side = min(image.size.width, max(1, width - 48))
      attachment.image = image
      attachment.bounds = CGRect(
        x: 0, y: 0, width: side, height: side * image.size.height / max(1, image.size.width))
      return NSAttributedString(attachment: attachment, attributes: attributes)
    }
    attributes.merge(span.attributes(font: style(block).0, style: .body, traits: traits)) { $1 }
    let label = span.text.isEmpty ? (span.file ?? "") : span.text
    return NSAttributedString(string: label, attributes: attributes)
  }
}
