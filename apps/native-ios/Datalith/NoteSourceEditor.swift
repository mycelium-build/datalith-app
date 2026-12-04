import SwiftUI

/// A note in editing (architecture §2.7): its raw source in the code font, tinted by the core's
/// styles, with the core's keyboard bar over the keyboard.
///
/// The text view loads its text once per generation, from the session the core holds for it (its
/// live text, so a view created again after a scene restore, a memory warning or a rotation never
/// starts over from a stale copy), and reports every change back. It starts with the caret where
/// the core put it (a double tap) and, when `anchorY` knows where that tap was, keeps the tapped
/// line where it was on screen. The keyboard's rise and fall are the core's to know: the keyboard
/// bar shows while it is up, the content bar while it is down.
struct NoteSourceEditor: View {
  let start: EditorStart
  /// Where on screen the double tap that opened the editor landed, if one did.
  let anchorY: CGFloat?

  var body: some View {
    // The session of this generation; a newer one means the next DocumentView is on its way.
    if let session = Core.shared.app.editor(), session.generation() == start.generation {
      SourceView(start: start, session: session, anchorY: anchorY)
    }
  }
}

private struct SourceView: UIViewRepresentable {
  let start: EditorStart
  let session: EditorSession
  let anchorY: CGFloat?
  @Environment(\.colorScheme) private var scheme
  @Environment(\.themeRevision) private var appearance
  @Environment(\.dynamicTypeSize) private var size

  @MainActor final class Coordinator: NSObject, UITextViewDelegate {
    var link: EditorLink?
    var observers: [NSObjectProtocol] = []
    var keyboardVisible: Bool?
    var look: Look?
    let tint = Tint()

    /// What the text view's colours and fonts follow.
    struct Look: Equatable {
      let scheme: ColorScheme
      let appearance: Int
      let size: DynamicTypeSize
    }

    func textViewDidChange(_ view: UITextView) {
      link?.changed()
    }

    func textViewDidChangeSelection(_ view: UITextView) {
      link?.report()
      DispatchQueue.main.async { (view as? EditorTextView)?.revealCaret() }
    }

    /// Return at a caret with no marked text: the core's list rules (continue the item, step out
    /// of an empty nested one, end the list). With no plan the text view inserts its line break.
    func textView(
      _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
    ) -> Bool {
      guard text == "\n", range.length == 0, view.markedTextRange == nil, let link,
        let plan = link.planReturn()
      else { return true }
      link.apply(plan)
      return false
    }

    /// The keyboard rose or fell: the content bar shows only while it is down (the core decides).
    func keyboardChanged(_ visible: Bool) {
      guard visible != keyboardVisible, let link else { return }
      keyboardVisible = visible
      link.session.keyboardChanged(visible: visible)
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIView(context: Context) -> EditorTextView {
    let view = EditorTextView(usingTextLayoutManager: true)
    let text = session.text()
    view.text = text
    let length = UInt32(text.utf16.count)
    let selection = session.selection()
    let from = Int(min(min(selection.start, selection.end), length))
    view.selectedRange = NSRange(
      location: from, length: Int(min(max(selection.start, selection.end), length)) - from)
    view.initialCaretY = anchorY
    view.focusOnOpen = start.focus
    view.contentInsetAdjustmentBehavior = .never
    view.isEditable = true
    view.backgroundColor = .clear
    view.accessibilityLabel = start.label
    view.accessibilityIdentifier = "noteEditor"
    view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 24, right: 16)
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.autocapitalizationType = .sentences
    view.clipsToBounds = true
    view.delegate = context.coordinator
    let coordinator = context.coordinator
    let link = EditorLink(session: session, view: view)
    coordinator.link = link
    Core.shared.editor = link
    view.inputAccessoryView = KeyboardBarHost(link: link)
    view.textReported = { [weak view, tint = coordinator.tint] text, composing in
      guard let view, !composing else { return }
      tint.request(text, session: session, view: view)
    }
    let rise = NotificationCenter.default.addObserver(
      forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main
    ) { [weak view, weak coordinator] event in
      let frame = event.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect
      MainActor.assumeIsolated {
        guard let view, let coordinator, view.isFirstResponder, let window = view.window,
          let frame
        else { return }
        let local = window.convert(frame, from: window.screen.coordinateSpace)
        coordinator.keyboardChanged(
          window.bounds.intersection(local).height > window.safeAreaInsets.bottom)
      }
    }
    let fall = NotificationCenter.default.addObserver(
      forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main
    ) { [weak coordinator] _ in
      MainActor.assumeIsolated { coordinator?.keyboardChanged(false) }
    }
    coordinator.observers = [rise, fall]
    return view
  }

  func updateUIView(_ view: EditorTextView, context: Context) {
    let look = Coordinator.Look(scheme: scheme, appearance: appearance, size: size)
    guard context.coordinator.look != look else { return }
    context.coordinator.look = look
    context.coordinator.tint.restyle(view, session: session)
    (view.inputAccessoryView as? KeyboardBarHost)?.themeChanged()
    DispatchQueue.main.async { view.revealCaret() }
  }

  static func dismantleUIView(_ view: EditorTextView, coordinator: Coordinator) {
    // The last input reaches the session before the view goes (a scene torn down, editing left).
    coordinator.link?.report()
    if let link = coordinator.link, Core.shared.editor === link { Core.shared.editor = nil }
    for observer in coordinator.observers { NotificationCenter.default.removeObserver(observer) }
  }
}

/// The syntax tint (`EditorSession.styles`), computed off the main thread for the latest text the
/// session has, and painted when it still matches the text view. Until then, the runs already
/// painted move with the text as it is edited, as attributes of the text storage do.
@MainActor private final class Tint {
  private static let queue = DispatchQueue(label: "editor.tint", qos: .userInitiated)
  /// The text to tint next, while a computation runs.
  private var pending: String?
  private var running = false
  private var latest: String?

  func request(_ text: String, session: EditorSession, view: UITextView) {
    latest = text
    guard !running else {
      pending = text
      return
    }
    running = true
    Self.queue.async { [weak self, weak view] in
      let runs = session.styles(text: text)
      DispatchQueue.main.async {
        guard let self else { return }
        self.running = false
        if let view, text == self.latest, view.markedTextRange == nil {
          Self.paint(view, runs: runs)
        }
        if let next = self.pending {
          self.pending = nil
          if let view { self.request(next, session: session, view: view) }
        }
      }
    }
  }

  /// The theme or the text size changed: everything is painted again.
  func restyle(_ view: UITextView, session: EditorSession) {
    view.backgroundColor = Theme.canvasUI
    view.tintColor = Theme.caret
    let base = Self.base(view)
    view.typingAttributes = base
    if view.markedTextRange == nil {
      view.textStorage.setAttributes(
        base, range: NSRange(location: 0, length: view.textStorage.length))
    }
    request(view.text ?? "", session: session, view: view)
  }

  private static func base(_ view: UITextView) -> [NSAttributedString.Key: Any] {
    [
      .font: ThemeFonts.ui(.code, traits: view.traitCollection),
      .foregroundColor: Theme.inkUI,
    ]
  }

  private static func paint(_ view: UITextView, runs: [EditorStyle]) {
    let storage = view.textStorage
    let length = storage.length
    let base = base(view)
    let body = base[.font] as? UIFont ?? .preferredFont(forTextStyle: .body)
    let ink = base[.foregroundColor] as? UIColor ?? .label
    let code = Theme.mutedSurfaceUI
    var faces: [Int: UIFont] = [:]
    storage.beginEditing()
    storage.setAttributes(base, range: NSRange(location: 0, length: length))
    for run in runs {
      let start = min(Int(run.start), length)
      let range = NSRange(location: start, length: min(Int(run.end), length) - start)
      guard range.length > 0 else { continue }
      var attributes: [NSAttributedString.Key: Any] = [.foregroundColor: run.role.color(text: ink)]
      // A heading's run, its marks included, at the theme's heading scale (`EditorStyle.heading`).
      let face = (run.bold ? 1 : 0) | (run.italic ? 2 : 0) | (Int(run.heading) << 2)
      if face != 0 {
        var traits: UIFontDescriptor.SymbolicTraits = []
        if run.bold { traits.insert(.traitBold) }
        if run.italic { traits.insert(.traitItalic) }
        let font = faces[face] ?? {
          let sized = run.heading == 0 ? body : body.withSize(
            body.pointSize * CGFloat(ThemeFonts.headingPercent(Int(run.heading))) / 100)
          return traits.isEmpty ? sized : sized.withTraits(traits)
        }()
        faces[face] = font
        attributes[.font] = font
      }
      if run.code { attributes[.backgroundColor] = code }
      storage.addAttributes(attributes, range: range)
    }
    storage.endEditing()
    view.typingAttributes = base
  }
}

/// The keyboard bar over the keyboard: the core's `KeyboardBarView`, drawn by the surface host.
private final class KeyboardBarHost: UIInputView {
  private let host: UIHostingController<KeyboardBar>

  init(link: EditorLink) {
    host = UIHostingController(rootView: KeyboardBar(link: link))
    super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 48), inputViewStyle: .default)
    allowsSelfSizing = false
    autoresizingMask = [.flexibleWidth]
    host.view.translatesAutoresizingMaskIntoConstraints = false
    host.view.backgroundColor = .clear
    addSubview(host.view)
    NSLayoutConstraint.activate([
      host.view.leadingAnchor.constraint(equalTo: leadingAnchor),
      host.view.trailingAnchor.constraint(equalTo: trailingAnchor),
      host.view.topAnchor.constraint(equalTo: topAnchor),
      host.view.bottomAnchor.constraint(equalTo: bottomAnchor),
    ])
    themeChanged()
  }

  required init?(coder: NSCoder) { nil }

  func themeChanged() {
    backgroundColor = UIColor(Theme.canvas)
  }
}

private struct KeyboardBar: View {
  let link: EditorLink

  var body: some View {
    let keyboard = Core.shared.store.keyboard
    SurfaceHost(
      surface: keyboard.bar,
      dispatch: { action in
        // A key of this bar goes to the session of its generation, so its plan lands in the text
        // view in the same turn; with no view for it, ✓ still leaves editing.
        guard case .command(let id) = action else { return Core.shared.dispatch(action) }
        if link.session.generation() == keyboard.generation {
          link.command(id)
        } else if let session = Core.shared.app.editor(),
          session.generation() == keyboard.generation
        {
          _ = session.command(id: id)
        }
      },
      suggestions: keyboard.suggestions,
      accept: { suggestion in
        if link.session.generation() == keyboard.generation { link.accept(suggestion.target) }
      }
    )
    .overlay(alignment: .top) { Theme.border.frame(height: 1 / UIScreen.main.scale) }
    .appAppearance()
    // The bar keeps its height over the keyboard at the largest text sizes: its glyphs are fixed
    // (bar glyphs), and its suggestions' text stops growing where the bar would clip it.
    .dynamicTypeSize(...DynamicTypeSize.xLarge)
  }
}
