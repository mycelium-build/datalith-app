import SwiftUI

struct NoteEditor: View {
  let draft: NoteDraft
  let finished: (String) -> Void
  @Environment(\.editingNotice) private var notice
  @Environment(\.scenePhase) private var phase
  @State private var controls: EditorControls
  @State private var attachment: AttachmentKind?
  @State private var conflict = false
  @State private var finding = false
  @State private var matches = TextMatches()

  init(draft: NoteDraft, catalog: MobileCatalog, finished: @escaping (String) -> Void) {
    self.draft = draft
    self.finished = finished
    _controls = State(initialValue: EditorControls(path: draft.entry.path, catalog: catalog))
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      FileTitle(entry: draft.entry, spacing: Tokens.fib8)
        .frame(maxWidth: Tokens.measure, alignment: .leading)
        .padding(.horizontal, Tokens.marginIos)
        .frame(maxWidth: .infinity)
      SourceEditor(draft: draft, controls: controls, matches: matches)
        .frame(maxWidth: Tokens.measure + 2 * Tokens.marginIos)
        .frame(maxWidth: .infinity)
        .safeAreaInset(edge: .bottom) { notice }
        .task {
          await Task.yield()
          if !Task.isCancelled { controls.focus() }
        }
      if let error = draft.error {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          Text(error == .Conflict ? "Changed elsewhere. Your draft is still here." : "Couldn’t save. Your draft is still here.")
          HStack {
            if error == .Conflict {
              Button("Resolve") { conflict = true }
            } else {
              Button("Save a Copy") { finish(copy: true) }
              Button("Try Again") { finish() }
            }
          }.buttonStyle(.bordered)
        }
        .textStyle(.uiSecondary)
        .padding(.horizontal, Tokens.marginIos)
      }
      Group {
        if finding {
          EditorFind(draft: draft, controls: controls, matches: $matches) {
            matches = TextMatches()
            finding = false
            controls.focus()
          }
        } else {
          EditorBar(controls: controls, attach: { attachment = $0 }, find: {
            if controls.pad { controls.togglePad() }
            finding = true
          }, done: { finish() })
        }
      }
      .padding(.horizontal, Tokens.fib13)
      .padding(.bottom, Tokens.fib5)
    }
    .padding(.top, Tokens.fib13)
    .background(Colors.surface.ignoresSafeArea())
    .disabled(draft.finishing)
    .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification),
               perform: controls.measureKeyboard)
    .modifier(AttachmentPicker(kind: $attachment, draft: draft, controls: controls))
    .onChange(of: phase) { _, value in
      if value != .active { draft.flush() }
    }
    .onChange(of: draft.error, initial: true) { _, error in
      if error != nil { Feedback.reject() }
      conflict = error == .Conflict
    }
    .alert("“\(draft.entry.title)” changed elsewhere", isPresented: $conflict) {
      Button("Keep Both") { finish(copy: true) }
      Button("Use the Other Version", role: .destructive) { draft.useOtherVersion(done: finished) }
      Button("Keep Writing", role: .cancel) {}
    } message: {
      Text("Another device changed this note while you were writing. Which version do you want to keep?")
    }
    .onDisappear { draft.flush() }
  }

  private func finish(copy: Bool = false) {
    controls.resign()
    draft.finish(copy: copy, done: finished)
  }
}

struct SourceEditor: UIViewRepresentable {
  let draft: NoteDraft
  let controls: EditorControls
  let matches: TextMatches
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.colorScheme) private var scheme

  func makeCoordinator() -> Coordinator { Coordinator(draft: draft, controls: controls) }

  func makeUIView(context: Context) -> CaretTextView {
    let view = CaretTextView(usingTextLayoutManager: false)
    view.contentInsetAdjustmentBehavior = .never
    view.backgroundColor = .clear
    view.tintColor = UIColor(Colors.accent)
    view.textContainer.lineFragmentPadding = 0
    view.textContainerInset = UIEdgeInsets(top: 5, left: Tokens.marginIos, bottom: 13, right: Tokens.marginIos)
    view.adjustsFontForContentSizeCategory = true
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.text = draft.source
    view.selectedRange = NSRange(location: draft.cursor, length: 0)
    view.initialCursor = draft.cursor
    controls.connect(view)
    draft.connect(controls)
    view.delegate = context.coordinator
    return view
  }

  func updateUIView(_ view: CaretTextView, context: Context) {
    let coordinator = context.coordinator
    guard coordinator.size != size || coordinator.scheme != scheme || coordinator.matches != matches else { return }
    coordinator.size = size
    coordinator.scheme = scheme
    coordinator.matches = matches
    coordinator.style(view)
  }

  final class Coordinator: NSObject, UITextViewDelegate {
    let draft: NoteDraft
    var size: DynamicTypeSize?
    var scheme: ColorScheme?

    var matches = TextMatches()
    let controls: EditorControls

    init(draft: NoteDraft, controls: EditorControls) {
      self.draft = draft
      self.controls = controls
    }

    func textViewDidChangeSelection(_ textView: UITextView) {
      draft.rememberCursor(textView.selectedRange.location)
      DispatchQueue.main.async { [weak self] in self?.controls.refresh() }
    }

    func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
      text != "\n" || !controls.continueItem(range)
    }

    func textViewDidChange(_ view: UITextView) {
      draft.edited(view.text)
      controls.refresh()
      if view.markedTextRange == nil { style(view) }
    }

    @MainActor func style(_ view: UITextView) {
      let storage = view.textStorage
      let text = storage.string
      let font = TypeStyle(family: Preferences.shared.code, size: 17, weight: 400, leading: 1.45, relativeTo: .body)
      let normal = font.uiFont(at: size ?? .large)
      let bold = font.uiFont(at: size ?? .large, bold: true)
      let ink: [NSAttributedString.Key: Any] = [.font: normal, .foregroundColor: UIColor(Colors.text)]
      storage.beginEditing()
      storage.setAttributes(ink, range: NSRange(location: 0, length: storage.length))
      for match in text.matches(of: /(?m)^(?:#{1,6} |[-*] |[0-9]+\. |---$|> )|\*\*|\[\[|\]\]|\[[ xX]\]|\x60+/) {
        storage.addAttribute(.foregroundColor, value: UIColor(Colors.textMuted), range: NSRange(match.range, in: text))
      }
      for match in text.matches(of: /(?m)^#{1,6} .+$|\*\*[^\n]+?\*\*/) {
        storage.addAttribute(.font, value: bold, range: NSRange(match.range, in: text))
      }
      for match in text.matches(of: /\[\[([^\n\]]+)\]\]|\[[^\n\]]+\]\([^)\n]+\)/) {
        let range = match.1.map { $0.startIndex..<$0.endIndex } ?? match.range
        storage.addAttribute(.foregroundColor, value: UIColor(Colors.textLink), range: NSRange(range, in: text))
      }
      if let front = text.prefixMatch(of: /(?m)\A---\r?\n([\s\S]*?)^---\r?$/) {
        for match in front.1.matches(of: /(?m)^[^:\n]+:([^\n]*)/) {
          let range = NSRange(match.1.startIndex..<match.1.endIndex, in: text)
          storage.addAttribute(.foregroundColor, value: UIColor(Colors.success), range: range)
        }
      }
      for range in matches.ranges where NSMaxRange(range) <= storage.length {
        let color = range == matches.selected ? UIColor.systemYellow : UIColor(Colors.highlight)
        storage.addAttribute(.backgroundColor, value: color, range: range)
        if range == matches.selected { storage.addAttribute(.foregroundColor, value: UIColor.black, range: range) }
      }
      storage.endEditing()
      view.typingAttributes = ink
    }
  }
}

final class CaretTextView: UITextView {
  private var lastViewport = CGSize.zero
  var initialCursor: Int?

  override func didMoveToWindow() {
    super.didMoveToWindow()
    let center = NotificationCenter.default
    center.removeObserver(self, name: UIResponder.keyboardDidShowNotification, object: nil)
    if window != nil, initialCursor != nil {
      center.addObserver(self, selector: #selector(keyboardReady), name: UIResponder.keyboardDidShowNotification, object: nil)
    }
  }

  @objc private func keyboardReady() {
    guard isFirstResponder, initialCursor != nil else { return }
    revealCursor()
    initialCursor = nil
  }

  private func revealCursor() {
    guard initialCursor == selectedRange.location, let start = selectedTextRange?.start else {
      scrollRangeToVisible(selectedRange)
      return
    }
    if textLayoutManager == nil { layoutManager.ensureLayout(for: textContainer) }
    let y = caretRect(for: start).midY - bounds.height * 0.45
    let limit = contentSize.height - bounds.height + adjustedContentInset.bottom
    setContentOffset(CGPoint(x: 0, y: max(-adjustedContentInset.top, min(limit, y))), animated: false)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard window != nil else { return }
    if isDragging { initialCursor = nil }
    if lastViewport != bounds.size {
      lastViewport = bounds.size
      if initialCursor != nil || isFirstResponder { revealCursor() }
    }
  }
}
