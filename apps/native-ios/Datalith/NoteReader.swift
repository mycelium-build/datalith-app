import SwiftUI
import UIKit

extension NSAttributedString.Key {
  /// The block a run belongs to (`ReaderBlock.id`).
  static let readerBlock = Self("datalith.reader.block")
  /// The span a run shows, by its index in its block.
  static let readerSpan = Self("datalith.reader.span")
  /// Where the run starts and ends in the note's source, in UTF-16 code units.
  static let readerSource = Self("datalith.reader.source")
  static let readerSourceEnd = Self("datalith.reader.sourceEnd")
  /// A task's checkbox: its block.
  static let readerTask = Self("datalith.reader.task")
  /// An image span of the vault: one tap shows its file.
  static let readerImage = Self("datalith.reader.image")
  /// What `VoiceOver` says for an inline element drawn as an attachment.
  static let readerLabel = Self("datalith.reader.label")
}

/// What the reader reports to the core, from where a gesture landed in its text.
@MainActor struct ReaderTaps {
  let reader: ReaderView
  let dispatch: (Action) -> Void

  /// Two taps mean something: the vault is writable.
  var editable: Bool { reader.editAction != nil }

  /// Whether one tap at `index` of `text` is the reader's: a link, a checkbox, an image of the
  /// vault. Anywhere else one tap is the text view's (it clears a selection).
  func actionable(_ text: NSAttributedString, _ index: Int) -> Bool {
    guard index < text.length else { return false }
    let attributes = text.attributes(at: index, effectiveRange: nil)
    if attributes[.readerTask] != nil { return reader.tasksEnabled }
    if attributes[.readerImage] != nil { return true }
    return link(attributes) != nil
  }

  /// The span of a followable role at a run, if it is one.
  private func link(_ attributes: [NSAttributedString.Key: Any]) -> ReaderSpan? {
    guard let block = attributes[.readerBlock] as? Int, let at = attributes[.readerSpan] as? Int,
      reader.blocks.indices.contains(block), reader.blocks[block].spans.indices.contains(at)
    else { return nil }
    let span = reader.blocks[block].spans[at]
    return span.role.followable ? span : nil
  }

  /// The source offset at `index`: where its span's run starts plus how far in, within the span;
  /// a marker (a bullet, a number) gives its block's start.
  private func source(_ text: NSAttributedString, _ index: Int) -> UInt32? {
    guard index < text.length,
      let start = text.attribute(.readerSource, at: index, effectiveRange: nil) as? Int
    else { return nil }
    let end = text.attribute(.readerSourceEnd, at: index, effectiveRange: nil) as? Int ?? start
    var run = NSRange()
    let full = NSRange(location: 0, length: text.length)
    if text.attribute(.readerSpan, at: index, longestEffectiveRange: &run, in: full) == nil {
      return UInt32(start)
    }
    return UInt32(min(end, start + max(0, index - run.location)))
  }

  /// `count` taps at `index` of `text`.
  func tapped(_ text: NSAttributedString, _ index: Int, count: Int) {
    guard index < text.length else { return }
    let attributes = text.attributes(at: index, effectiveRange: nil)
    guard let block = attributes[.readerBlock] as? Int, let offset = source(text, index) else {
      return
    }
    if count == 1, attributes[.readerTask] != nil {
      if reader.tasksEnabled { dispatch(.readerCheckboxTapped(block: UInt32(block))) }
      return
    }
    let span = (attributes[.readerSpan] as? Int).map(UInt32.init)
    dispatch(
      .readerTapped(block: UInt32(block), span: span, sourceOffset: offset, count: UInt32(count)))
  }

  /// A long press at `index`: reported on a link only, the rest is the text's selection.
  func longPressed(_ text: NSAttributedString, _ index: Int) -> Bool {
    guard index < text.length else { return false }
    let attributes = text.attributes(at: index, effectiveRange: nil)
    guard link(attributes) != nil, let block = attributes[.readerBlock] as? Int,
      let offset = source(text, index)
    else { return false }
    let span = (attributes[.readerSpan] as? Int).map(UInt32.init)
    dispatch(.readerLongPressed(block: UInt32(block), span: span, sourceOffset: offset))
    return true
  }
}

/// The text view of a note in reading. It stays on screen while the core's view of the visit
/// changes (a task toggled), keeping its scroll.
struct ReaderTextHost: UIViewRepresentable {
  let view: DocumentView
  let reader: ReaderView
  let images: [String: UIImage]
  let width: CGFloat
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.themeRevision) private var appearance
  @Environment(\.colorScheme) private var scheme
  /// False while the reader waits, hidden, under the editor: it keeps no selection and no focus.
  @Environment(\.isEnabled) private var enabled

  /// What the text is built from: a new value rebuilds it.
  struct Inputs: Equatable {
    let reader: ReaderView
    let caption: String?
    let readOnly: String?
    let images: [String]
    let width: CGFloat
    let size: DynamicTypeSize
    let appearance: Int
    let scheme: ColorScheme
  }

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    var taps: ReaderTaps?
    var inputs: Inputs?
    let visit: UInt64
    let report: (UInt64, ViewPosition) -> Void

    init(visit: UInt64, report: @escaping (UInt64, ViewPosition) -> Void) {
      self.visit = visit
      self.report = report
    }

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
      (scrollView as? ReaderTextView)?.following = false
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
      if !decelerate { settled(scrollView) }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { settled(scrollView) }

    func scrollViewDidScrollToTop(_ scrollView: UIScrollView) { settled(scrollView) }

    /// Where the visit is left, once scrolling settles: the core keeps it for ← → and relaunch.
    private func settled(_ scrollView: UIScrollView) {
      guard let view = scrollView as? ReaderTextView, let anchor = view.topLine() else { return }
      view.anchor = anchor
      report(visit, ViewPosition(encoded: anchor.encoded))
    }

    @objc func tapped(_ recognizer: UITapGestureRecognizer) {
      guard let view = recognizer.view as? ReaderTextView, let taps,
        let index = view.index(at: recognizer.location(in: view),
                               near: recognizer.numberOfTapsRequired == 2)
      else { return }
      if recognizer.numberOfTapsRequired == 2, let position = view.closestPosition(to: recognizer.location(in: view)) {
        view.editAnchor?(view.caretRect(for: position).minY - view.bounds.minY)
      }
      taps.tapped(view.attributedText, index, count: recognizer.numberOfTapsRequired)
    }

    func textView(
      _ textView: UITextView, primaryActionFor textItem: UITextItem, defaultAction: UIAction
    ) -> UIAction? {
      // Links only: a checkbox's or an image's tap is the reader's own recognizer's.
      let index = textItem.range.location
      let text = textView.attributedText ?? NSAttributedString()
      guard let taps, index < text.length,
        text.attribute(.link, at: index, effectiveRange: nil) != nil,
        taps.actionable(text, index)
      else { return nil }
      return UIAction { _ in taps.tapped(text, index, count: 1) }
    }

    func textView(
      _ textView: UITextView, menuConfigurationFor textItem: UITextItem, defaultMenu: UIMenu
    ) -> UITextItem.MenuConfiguration? {
      let text = textView.attributedText ?? NSAttributedString()
      if taps?.longPressed(text, textItem.range.location) == true {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
      }
      return nil
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(visit: view.visit, report: frame.report) }

  func makeUIView(context: Context) -> ReaderTextView {
    let text = ReaderTextView(frame: .zero, textContainer: nil)
    // The TextKit 1 manager, before any text: tables and glyphs use one layout throughout.
    _ = text.layoutManager
    text.isEditable = false
    text.isSelectable = true
    text.backgroundColor = .clear
    text.hidesBottomBarEdge()
    text.alwaysBounceVertical = true
    text.contentInsetAdjustmentBehavior = .never
    text.textContainerInset = UIEdgeInsets(top: 18, left: 18, bottom: 64, right: 18)
    text.linkTextAttributes = [:]
    text.accessibilityIdentifier = ScreenId.noteReading.key
    text.delegate = context.coordinator
    text.anchor = frame.position(view.visit).flatMap { ReaderTextView.Anchor($0) }
    text.editAnchor = frame.anchor
    let coordinator = context.coordinator
    text.installReaderTaps(editable: reader.editAction != nil, target: coordinator,
                           action: #selector(Coordinator.tapped)) { [weak text] point in
      guard let text, let taps = coordinator.taps, let index = text.index(at: point, near: false)
      else { return false }
      // Links are the text view's own text items; checkboxes and images are the reader's.
      let attributes = text.attributedText.attributes(at: index, effectiveRange: nil)
      return attributes[.link] == nil && taps.actionable(text.attributedText, index)
    }
    return text
  }

  func updateUIView(_ text: ReaderTextView, context: Context) {
    if text.isSelectable != enabled {
      if !enabled, text.isFirstResponder { text.resignFirstResponder() }
      text.isSelectable = enabled
    }
    let taps = ReaderTaps(reader: reader, dispatch: dispatch)
    let coordinator = context.coordinator
    coordinator.taps = taps
    let inputs = Inputs(
      reader: reader, caption: view.caption, readOnly: view.readOnly,
      images: images.keys.sorted(), width: width, size: size, appearance: appearance,
      scheme: scheme)
    guard inputs != coordinator.inputs else { return }
    let widthChanged = coordinator.inputs?.width != width
    coordinator.inputs = inputs
    text.attributedText = ReaderText(
      view: view, reader: reader, images: images, width: width, traits: text.traitCollection,
      taps: taps
    ).build()
    text.installOverlays(taps: taps, editAction: reader.editAction, imageAction: reader.imageAction)
    // A new width moves the lines: the top line shown stays where it was.
    if widthChanged { text.following = true }
    text.setNeedsLayout()
  }
}

/// A selectable text view that keeps its top line across relayouts and lays the card, the tables
/// and the elements `VoiceOver` reads for inline attachments over their characters.
final class ReaderTextView: UITextView {
  /// The top line shown: a character and how far down its line the view starts.
  struct Anchor {
    let character: Int
    let line: CGFloat

    init(character: Int, line: CGFloat) {
      self.character = character
      self.line = line
    }

    /// This shell's encoding of `ViewPosition`.
    init?(_ position: ViewPosition) {
      let parts = position.encoded.split(separator: " ")
      guard parts.count == 2, let character = Int(parts[0]), let line = Double(parts[1]) else {
        return nil
      }
      self.init(character: character, line: CGFloat(line))
    }

    var encoded: String { "\(character) \(Double(line))" }
  }

  /// Where the view starts, applied on every layout until the user scrolls.
  var anchor: Anchor?
  var following = true
  /// Where on screen two taps landed, for the editor they open.
  var editAnchor: ((CGFloat) -> Void)?
  private var overlays: [(range: NSRange, view: UIView, size: CGSize?)] = []
  private var editAction: String?
  private var taps: ReaderTaps?

  /// The character under `point` (a glyph's, or the closest one when `near`).
  func index(at point: CGPoint, near: Bool) -> Int? {
    guard !containsOverlay(at: point), attributedText.length > 0 else { return nil }
    let inContainer = CGPoint(
      x: point.x - textContainerInset.left, y: point.y - textContainerInset.top)
    let glyph = layoutManager.glyphIndex(for: inContainer, in: textContainer)
    guard glyph < layoutManager.numberOfGlyphs else { return nil }
    let box = layoutManager.boundingRect(
      forGlyphRange: NSRange(location: glyph, length: 1), in: textContainer)
    guard near || box.contains(inContainer) else { return nil }
    return min(layoutManager.characterIndexForGlyph(at: glyph), attributedText.length - 1)
  }

  /// The top line shown now.
  func topLine() -> Anchor? {
    let point = CGPoint(
      x: textContainer.lineFragmentPadding, y: contentOffset.y - textContainerInset.top)
    let glyph = layoutManager.glyphIndex(for: point, in: textContainer)
    guard glyph < layoutManager.numberOfGlyphs else { return nil }
    let line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
    return Anchor(character: layoutManager.characterIndexForGlyph(at: glyph), line: point.y - line.minY)
  }

  /// The card, the tables, and an element per checkbox and image for `VoiceOver`.
  func installOverlays(taps: ReaderTaps, editAction: String?, imageAction: String) {
    self.taps = taps
    self.editAction = editAction
    for overlay in overlays { overlay.view.removeFromSuperview() }
    overlays.removeAll()
    let full = NSRange(location: 0, length: attributedText.length)
    attributedText.enumerateAttribute(.attachment, in: full) { attachment, range, _ in
      let shown: UIView
      if let table = attachment as? ReaderTable {
        shown = table.makeScrollView()
      } else if let card = attachment as? PropertiesAttachment {
        shown = card.card
      } else {
        return
      }
      addSubview(shown)
      overlays.append((range, shown, (attachment as? NSTextAttachment)?.bounds.size))
    }
    let text = attributedText ?? NSAttributedString()
    text.enumerateAttribute(.readerLabel, in: full) { value, range, _ in
      guard let label = value as? String else { return }
      let element = ReaderAccessibilityView()
      element.isAccessibilityElement = true
      element.accessibilityLabel = label
      if let checked = text.attribute(.readerTask, at: range.location, effectiveRange: nil) as? Int {
        let task = taps.reader.blocks.indices.contains(checked) && taps.reader.blocks[checked].task == true
        element.accessibilityTraits = taps.reader.tasksEnabled ? [.toggleButton] : [.toggleButton, .notEnabled]
        element.accessibilityValue = task ? "1" : "0"
        if taps.reader.tasksEnabled {
          element.activate = { taps.tapped(text, range.location, count: 1) }
        }
      } else {
        element.accessibilityTraits = .image
        if text.attribute(.readerImage, at: range.location, effectiveRange: nil) != nil {
          let open = { taps.tapped(text, range.location, count: 1) }
          element.activate = open
          element.accessibilityCustomActions = [
            UIAccessibilityCustomAction(name: imageAction) { _ in
              open()
              return true
            }
          ]
        }
      }
      addSubview(element)
      overlays.append((range, element, nil))
    }
    setNeedsLayout()
  }

  /// "Edit here" (the core's name for two taps), at the first block on screen.
  override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
    get {
      guard let editAction, let taps else { return nil }
      return [
        UIAccessibilityCustomAction(name: editAction) { [weak self] _ in
          guard let self else { return false }
          let top = topLine()?.character ?? 0
          let text = attributedText ?? NSAttributedString()
          let index = (top..<text.length).first {
            text.attribute(.readerSource, at: $0, effectiveRange: nil) != nil
          }
          guard let index else { return false }
          taps.tapped(text, index, count: 2)
          return true
        }
      ]
    }
    set {}
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard bounds.width > 0, bounds.height > 0 else { return }
    if following, let anchor, window != nil, !isTracking, !isDecelerating,
      anchor.character < textStorage.length
    {
      layoutManager.ensureLayout(for: textContainer)
      let glyph = layoutManager.glyphIndexForCharacter(at: anchor.character)
      let line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
      let offset = textContainerInset.top + line.minY + anchor.line
      let target = min(max(0, contentSize.height - bounds.height), max(0, offset))
      if abs(contentOffset.y - target) > 0.1 { contentOffset.y = target }
    }
    for overlay in overlays {
      let glyph = layoutManager.glyphRange(forCharacterRange: overlay.range, actualCharacterRange: nil)
      let rect = layoutManager.boundingRect(forGlyphRange: glyph, in: textContainer)
      let size = overlay.size ?? rect.size
      overlay.view.frame = CGRect(
        x: textContainerInset.left + rect.minX, y: textContainerInset.top + rect.minY,
        width: size.width, height: size.height)
      bringSubviewToFront(overlay.view)
    }
  }

  /// A table or the card is under `point`: its own views take the touch.
  private func containsOverlay(at point: CGPoint) -> Bool {
    overlays.contains { $0.size != nil && $0.view.frame.contains(point) }
  }
}

/// `VoiceOver`'s element for an inline attachment. Direct touches stay with the text view.
final class ReaderAccessibilityView: UIView {
  var activate: (() -> Void)?
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { false }
  override func accessibilityActivate() -> Bool {
    guard let activate else { return false }
    activate()
    return true
  }
}

/// One tap and two taps on disjoint places: one tap only where `isMine` says the reader acts (a
/// checkbox, an image, a table's link), two taps everywhere else. The text view's own taps wait
/// for these to fail, so two taps edit instead of selecting a word.
final class ReaderTap: UITapGestureRecognizer, UIGestureRecognizerDelegate {
  var isMine: ((CGPoint) -> Bool)?

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch
  ) -> Bool {
    isMine?(touch.location(in: view)) == (numberOfTapsRequired == 1)
  }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool {
    guard let tap = other as? UITapGestureRecognizer, !(tap is ReaderTap) else { return false }
    return tap.numberOfTapsRequired == numberOfTapsRequired
  }
}

extension UIView {
  func installReaderTaps(
    editable: Bool, target: Any, action: Selector, isMine: @escaping (CGPoint) -> Bool
  ) {
    for count in editable ? [1, 2] : [1] {
      let tap = ReaderTap(target: target, action: action)
      tap.numberOfTapsRequired = count
      tap.isMine = isMine
      tap.delegate = tap
      addGestureRecognizer(tap)
    }
  }
}

/// A note in reading (spec §3.8, §5.2, §5.13): the caption, the properties card and the blocks, at
/// most 700 points wide. The images of the vault load through the shell's loader until S9C.
struct NoteReader: View {
  let view: DocumentView
  let reader: ReaderView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @State private var images: [String: UIImage] = [:]

  private var files: [String] {
    reader.blocks.flatMap(\.spans).compactMap { $0.role == .image ? $0.file : nil }
  }

  var body: some View {
    GeometryReader { geo in
      ReaderTextHost(
        view: view, reader: reader, images: images, width: geo.size.width, frame: frame,
        dispatch: dispatch)
    }
    .frame(maxWidth: 700)
    .frame(maxWidth: .infinity)
    .task(id: files) {
      var loaded: [String: UIImage] = [:]
      for file in Set(files) {
        if let image = await frame.loadImage(file) { loaded[file] = image }
        if Task.isCancelled { return }
      }
      if !loaded.isEmpty { images = loaded }
    }
  }
}
