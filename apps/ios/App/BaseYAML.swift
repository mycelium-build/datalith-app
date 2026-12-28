import SwiftUI

struct BaseYAML: View {
  let entry: Entry
  let original: String
  let save: (BaseChange) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var draft: YAMLText
  @State private var issue: BaseIssue?
  @State private var discard = false

  init(entry: Entry, original: String, save: @escaping (BaseChange) -> Void) {
    self.entry = entry
    self.original = original
    self.save = save
    _draft = State(initialValue: YAMLText(original))
  }

  var body: some View {
    NavigationStack {
      VStack(alignment: .leading, spacing: Tokens.fib8) {
        YAMLSource(draft: draft)
        if let issue {
          Button { draft.reveal(issue) } label: {
            Text("Line \(issue.line) · \(issue.message)")
              .textStyle(.uiSecondary).foregroundStyle(Colors.danger)
              .multilineTextAlignment(.leading)
          }
        }
        HStack(spacing: Tokens.fib8) {
          HStack(spacing: 0) {
            key(.indent, "Indent") { draft.indent(increase: true) }
            key(.outdent, "Outdent") { draft.indent(increase: false) }
            ForEach([":", "-"], id: \.self) { token in
              Button { draft.view?.insertText(token) } label: { Text(token).textStyle(.code).frame(maxWidth: .infinity) }
            }
            key(.undo, "Undo") { draft.view?.undoManager?.undo() }.disabled(!draft.canUndo)
            key(.redo, "Redo") { draft.view?.undoManager?.redo() }.disabled(!draft.canRedo)
          }
          .padding(.horizontal, Tokens.fib5).frame(maxWidth: 268).glassEffect()
          Spacer(minLength: 0)
          Button {
            issue = validateBase(source: draft.text)
            if let issue { draft.reveal(issue) } else { save(.definition(entry, original, draft.text)) }
          } label: { PixelIcon(.check).frame(width: Tokens.iconMd, height: Tokens.iconMd) }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .controlSize(.large)
            .tint(Colors.accent)
            .accessibilityLabel("Save")
        }.padding(.bottom, Tokens.fib5)
      }
      .padding(.horizontal, Tokens.fib13)
      .background(Colors.surface)
      .navigationTitle(entry.title).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(role: .cancel) {
            if draft.text.utf8.elementsEqual(original.utf8) { dismiss() } else { discard = true }
          }
        }
      }
      .alert("Discard changes?", isPresented: $discard) {
        Button("Discard", role: .destructive) { dismiss() }
        Button("Keep Editing", role: .cancel) {}
      }
      .task(id: draft.text) {
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        let result = await Task.detached { [text = draft.text] in validateBase(source: text) }.value
        if !Task.isCancelled { issue = result }
      }
    }
    .tint(Colors.text)
  }

  private func key(_ icon: Icon, _ label: LocalizedStringKey, perform: @escaping () -> Void) -> some View {
    Button(action: perform) {
      PixelIcon(icon).frame(maxWidth: .infinity, minHeight: Tokens.rowIos).contentShape(Rectangle())
    }.accessibilityLabel(label)
  }
}

@Observable @MainActor private final class YAMLText: NSObject, UITextViewDelegate {
  @ObservationIgnored private(set) weak var view: UITextView?
  func connect(_ editor: UITextView) { view = editor }
  private(set) var text: String
  private(set) var canUndo = false
  private(set) var canRedo = false

  init(_ text: String) { self.text = text }

  func textViewDidChange(_ view: UITextView) {
    text = view.text
    if view.markedTextRange == nil { style(view) }
    DispatchQueue.main.async { [weak self] in
      self?.canUndo = view.undoManager?.canUndo == true
      self?.canRedo = view.undoManager?.canRedo == true
    }
  }

  func style(_ view: UITextView) {
    let storage = view.textStorage
    let range = NSRange(location: 0, length: storage.length)
    storage.beginEditing()
    storage.addAttribute(.foregroundColor, value: UIColor(Colors.text), range: range)
    for match in text.matches(of: /(?m)^[ \t]*(?:-[ \t]+)?([^#:\n]+?):(?=\s|$)/) {
      let key = NSRange(match.1.startIndex..<match.1.endIndex, in: text)
      storage.addAttribute(.foregroundColor, value: UIColor(Colors.textLink), range: key)
    }
    for match in text.matches(of: /(?m)(?:^|[ \t])((?:true|false|null|ASC|DESC|-?\d+(?:\.\d+)?)\b|#[^\n]*)/) {
      let token = NSRange(match.1.startIndex..<match.1.endIndex, in: text)
      let color = match.1.hasPrefix("#") ? Colors.textMuted : Colors.prioBInk
      storage.addAttribute(.foregroundColor, value: UIColor(color), range: token)
    }
    storage.endEditing()
    view.typingAttributes[.foregroundColor] = UIColor(Colors.text)
  }

  func indent(increase: Bool) {
    guard let view else { return }
    let raw = text as NSString
    let range = raw.lineRange(for: view.selectedRange)
    let line = raw.substring(with: range)
    var result = ""
    var start = line.startIndex
    while start < line.endIndex {
      let next = line[start...].firstIndex(where: \.isNewline).map { line.index(after: $0) } ?? line.endIndex
      let part = String(line[start..<next])
      result += increase ? "  " + part : String(part.dropFirst(part.prefix(2).prefix(while: { $0 == " " }).count))
      start = next
    }
    if range.length == 0 && increase { result = "  " }
    view.selectedRange = range
    view.insertText(result)
    view.selectedRange = NSRange(location: range.location, length: result.utf16.count)
  }

  func reveal(_ issue: BaseIssue) {
    guard let view else { return }
    let raw = text as NSString
    var range = NSRange(location: 0, length: 0)
    for _ in 0..<issue.line {
      guard NSMaxRange(range) < raw.length else { break }
      range = raw.lineRange(for: NSRange(location: NSMaxRange(range), length: 0))
    }
    view.selectedRange = range
    view.scrollRangeToVisible(range)
  }
}

private struct YAMLSource: UIViewRepresentable {
  let draft: YAMLText
  @Environment(\.dynamicTypeSize) private var size

  func makeUIView(context: Context) -> CaretTextView {
    let view = CaretTextView(usingTextLayoutManager: true)
    view.backgroundColor = .clear
    view.tintColor = UIColor(Colors.accent)
    view.autocorrectionType = .no
    view.autocapitalizationType = .none
    view.smartQuotesType = .no
    view.smartDashesType = .no
    view.text = draft.text
    view.delegate = draft
    draft.connect(view)
    DispatchQueue.main.async { view.becomeFirstResponder() }
    return view
  }

  func updateUIView(_ view: CaretTextView, context: Context) {
    view.textColor = UIColor(Colors.text)
    view.font = TypeStyle.code.uiFont(at: size)
    if view.markedTextRange == nil { draft.style(view) }
  }
}
