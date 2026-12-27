import SwiftUI

struct NoteEditor: View {
  let draft: NoteDraft
  let finished: (String) -> Void
  @Environment(\.scenePhase) private var phase
  @State private var controls = EditorControls()

  var body: some View {
    VStack(alignment: .leading, spacing: Tokens.fib8) {
      Text(draft.entry.title).textStyle(.noteTitle).padding(.horizontal, Tokens.marginIos)
      SourceEditor(draft: draft, controls: controls)
        .task {
          await Task.yield()
          if !Task.isCancelled { controls.focus() }
        }
      if let error = draft.error {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          Text(error == .Conflict ? "Changed elsewhere. Your draft is still here." : "Couldn’t save. Your draft is still here.")
          HStack {
            Button("Save a Copy") { finish(copy: true) }
            Button("Try Again") { finish() }
          }.buttonStyle(.bordered)
        }
        .textStyle(.uiSecondary)
        .padding(.horizontal, Tokens.marginIos)
      }
      HStack {
        Spacer()
        Button { finish() } label: {
          PixelIcon(.check).frame(width: Tokens.iconMd, height: Tokens.iconMd)
        }
        .buttonStyle(.glassProminent)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .tint(Colors.accent)
        .accessibilityLabel("Done")
      }
      .padding(.horizontal, Tokens.fib13)
      .padding(.bottom, Tokens.fib5)
    }
    .frame(maxWidth: Tokens.measure)
    .padding(.top, Tokens.fib13)
    .background(Colors.surface.ignoresSafeArea())
    .disabled(draft.finishing)
    .onChange(of: phase) { _, value in
      if value != .active { draft.flush() }
    }
    .onDisappear { draft.flush() }
  }

  private func finish(copy: Bool = false) {
    controls.resign()
    draft.finish(copy: copy, done: finished)
  }
}

@MainActor
final class EditorControls {
  private weak var editor: UITextView?

  func connect(_ editor: UITextView) { self.editor = editor }
  func focus() {
    guard let editor else { return }
    editor.becomeFirstResponder()
    editor.scrollRangeToVisible(editor.selectedRange)
  }

  func resign() { editor?.resignFirstResponder() }
}

struct SourceEditor: UIViewRepresentable {
  let draft: NoteDraft
  let controls: EditorControls
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.colorScheme) private var scheme

  func makeCoordinator() -> Coordinator { Coordinator(draft: draft) }

  func makeUIView(context: Context) -> CaretTextView {
    let view = CaretTextView(usingTextLayoutManager: true)
    view.backgroundColor = .clear
    view.tintColor = UIColor(Colors.accent)
    view.textContainer.lineFragmentPadding = 0
    view.textContainerInset = UIEdgeInsets(top: 5, left: Tokens.marginIos, bottom: 13, right: Tokens.marginIos)
    view.adjustsFontForContentSizeCategory = true
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.text = draft.original
    view.selectedRange = NSRange(location: draft.cursor, length: 0)
    controls.connect(view)
    view.delegate = context.coordinator
    return view
  }

  func updateUIView(_ view: CaretTextView, context: Context) {
    let coordinator = context.coordinator
    guard coordinator.size != size || coordinator.scheme != scheme else { return }
    coordinator.size = size
    coordinator.scheme = scheme
    coordinator.style(view)
  }

  final class Coordinator: NSObject, UITextViewDelegate {
    let draft: NoteDraft
    var size: DynamicTypeSize?
    var scheme: ColorScheme?

    init(draft: NoteDraft) { self.draft = draft }

    func textViewDidChange(_ view: UITextView) {
      draft.edited(view.text)
      if view.markedTextRange == nil { style(view) }
    }

    @MainActor func style(_ view: UITextView) {
      let storage = view.textStorage
      let text = storage.string
      let font = TypeStyle(family: .code, size: 17, weight: 400, leading: 1.45, relativeTo: .body)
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
      storage.endEditing()
      view.typingAttributes = ink
    }
  }
}

final class CaretTextView: UITextView {
  private var lastViewport = CGSize.zero

  override func layoutSubviews() {
    super.layoutSubviews()
    guard window != nil else { return }
    if lastViewport != bounds.size {
      lastViewport = bounds.size
      if isFirstResponder { scrollRangeToVisible(selectedRange) }
    }
  }
}
