import SwiftUI

struct BaseYAML: View {
  let entry: Entry
  @State private var original: String
  @Environment(\.scenePhase) private var phase
  @Binding private var conflict: Bool
  let stored: FileDraft<StoredText>
  let save: (BaseChange) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var draft: YAMLText
  @State private var discard = false

  init(entry: Entry, original: String, data: BaseSnapshot?, stored: FileDraft<StoredText>,
    conflict: Binding<Bool>, save: @escaping (BaseChange) -> Void) {
    self.entry = entry
    self.stored = stored
    let previous = stored.read()
    _original = State(initialValue: previous?.original ?? original)
    _conflict = conflict
    self.save = save
    _draft = State(initialValue: YAMLText(previous?.text ?? original, index: Int(data?.info.selected ?? 0), properties: data?.info.columns.map(\.source) ?? []))
  }

  var body: some View {
    NavigationStack {
      YAMLSource(draft: draft)
      .safeAreaBar(edge: .bottom, spacing: Tokens.fib8) {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          if let issue = draft.issue, draft.showIssue {
            Button { draft.reveal(issue) } label: {
              Text("Line \(issue.line) · \(issue.message)")
                .textStyle(.uiSecondary).foregroundStyle(Colors.danger)
                .multilineTextAlignment(.leading)
            }.buttonStyle(.glass)
          } else if !draft.words.isEmpty {
            ScrollView(.horizontal) {
              HStack {
                ForEach(draft.words, id: \.self) { word in
                  Button(word.hasSuffix(": ") ? String(word.dropLast(2)) : word) { draft.accept(word) }
                    .buttonStyle(.glass)
                }
              }
            }.scrollIndicators(.hidden)
          }
          HStack(spacing: Tokens.fib8) {
            HStack(spacing: 0) {
              key(.indent, "Indent") { draft.indent(increase: true) }
              key(.outdent, "Outdent") { draft.indent(increase: false) }
              ForEach([":", "-"], id: \.self) { token in
                Button { draft.punctuation(token) } label: { Text(token).textStyle(.code).frame(maxWidth: .infinity) }
              }
              key(.undo, "Undo") { draft.view?.undoManager?.undo() }.disabled(!draft.canUndo)
              key(.redo, "Redo") { draft.view?.undoManager?.redo() }.disabled(!draft.canRedo)
            }
            .padding(.horizontal, Tokens.fib5).frame(maxWidth: 268).glassEffect()
            Spacer(minLength: 0)
            Button {
              save(.definition(entry, original, draft.text))
            } label: { PixelIcon(.check) }
              .buttonStyle(RoundControl(.floating, prominent: true))
              .accessibilityLabel("Save")
          }.padding(.bottom, Tokens.fib5)
        }
      }
      .padding(.horizontal, Tokens.fib13)
      .background(Colors.surface)
      .navigationTitle(entry.title).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(role: .cancel) {
            if draft.text.utf8.elementsEqual(original.utf8) { cancel() } else { discard = true }
          }
        }
      }
      .alert("Discard changes?", isPresented: $discard) {
        Button("Discard", role: .destructive) { cancel() }
        Button("Keep Editing", role: .cancel) {}
      }
      .onChange(of: phase) { _, value in
        if value != .active {
          if draft.text.utf8.elementsEqual(original.utf8) { stored.clear() }
          else { stored.save(StoredText(original: original, text: draft.text)) }
        }
      }
      .alert("“\(entry.title)” changed elsewhere", isPresented: $conflict) {
        VersionChoices(keepBoth: { save(.copy(entry, draft.text)) }, useOther: { save(.reload) })
      } message: {
        Text("The file changed while you were writing. Which version do you want to keep?")
      }
      .task(id: draft.text) {
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        let result = await Task.detached { [text = draft.text] in validateBase(source: text) }.value
        if !Task.isCancelled { draft.report(result) }
      }
    }
    .tint(Colors.text)
  }

  private func cancel() {
    stored.clear()
    dismiss()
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

  private let properties: [String]
  let start: Int
  private(set) var words: [String] = []
  private var current = 0
  private var prefix = 0
  private(set) var issue: BaseIssue?
  func report(_ result: BaseIssue?) { issue = result }
  var showIssue: Bool { errorLine != current }
  private var errorLine: Int? { issue.map { max(0, Int($0.line) - 1) } }

  init(_ text: String, index: Int, properties: [String]) {
    self.text = text
    self.properties = properties
    let issue = validateBase(source: text)
    self.issue = issue
    let line = issue.map { max(0, Int($0.line) - 1) } ?? Int(baseYamlViewLine(source: text, index: UInt32(index)))
    start = NSMaxRange(Self.lineRange(line, in: text))
  }

  func textViewDidChangeSelection(_ view: UITextView) {
    guard view.markedTextRange == nil, view.selectedRange.location != NSNotFound else { return }
    let raw = view.text as NSString
    let cursor = view.selectedRange.location
    current = raw.substring(to: cursor).filter(\.isNewline).count
    guard view.selectedRange.length == 0 else { words = []; return }
    let help = baseYamlHelp(source: view.text, cursor: UInt32(cursor), properties: properties)
    prefix = Int(help.prefix)
    words = help.words
  }

  func accept(_ word: String) {
    guard let view, view.selectedRange.location >= prefix else { return }
    view.selectedRange = NSRange(location: view.selectedRange.location - prefix, length: prefix)
    view.insertText(word)
  }

  private func beforeCursor(_ view: UITextView) -> (Int, String) {
    let source = view.text as NSString
    let cursor = view.selectedRange.location
    let start = source.lineRange(for: NSRange(location: cursor, length: 0)).location
    return (start, source.substring(with: NSRange(location: start, length: cursor - start)))
  }

  func punctuation(_ token: String) {
    guard let view else { return }
    if token == ":" { view.insertText(": "); return }
    let selection = view.selectedRange
    let (start, line) = beforeCursor(view)
    let offset = start + line.prefix(while: { $0 == " " }).count
    let remove = (view.text as NSString).substring(from: offset).hasPrefix("- ")
    view.selectedRange = NSRange(location: offset, length: remove ? 2 : 0)
    view.insertText(remove ? "" : "- ")
    view.selectedRange = NSRange(location: max(offset, selection.location + (remove ? -2 : 2)), length: 0)
  }

  func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText input: String) -> Bool {
    guard input == "\n", view.markedTextRange == nil else { return true }
    let (start, line) = beforeCursor(view)
    if let continuation = baseYamlContinuation(line: line) {
      let ending = text.contains("\r\n") ? "\r\n" : "\n"
      guard !continuation.isEmpty || ending != "\n" else { return true }
      view.insertText(ending + continuation)
    } else {
      view.selectedRange = NSRange(location: start, length: NSMaxRange(range) - start)
      view.insertText(String(line.prefix(while: { $0 == " " }).dropFirst(2)))
    }
    return false
  }

  func textViewDidChange(_ view: UITextView) {
    text = view.text
    textViewDidChangeSelection(view)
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
    storage.removeAttribute(.backgroundColor, range: range)
    if let errorLine, errorLine != current {
      storage.addAttribute(.backgroundColor, value: UIColor(Colors.danger.opacity(0.2)),
        range: Self.lineRange(errorLine, in: text))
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

  static func lineRange(_ index: Int, in text: String) -> NSRange {
    let raw = text as NSString
    var start = 0
    var next = 0
    var end = 0
    for _ in 0...index {
      start = next
      if start >= raw.length { return NSRange(location: raw.length, length: 0) }
      raw.getLineStart(nil, end: &next, contentsEnd: &end, for: NSRange(location: start, length: 0))
    }
    return NSRange(location: start, length: end - start)
  }

  func reveal(_ issue: BaseIssue) {
    guard let view else { return }
    let range = Self.lineRange(max(0, Int(issue.line) - 1), in: text)
    view.selectedRange = NSRange(location: NSMaxRange(range), length: 0)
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
    view.selectedRange = NSRange(location: draft.start, length: 0)
    view.initialCursor = draft.start
    view.delegate = draft
    draft.connect(view)
    DispatchQueue.main.async {
      view.becomeFirstResponder()
      draft.textViewDidChangeSelection(view)
    }
    return view
  }

  func updateUIView(_ view: CaretTextView, context: Context) {
    view.textColor = UIColor(Colors.text)
    view.font = TypeStyle.code.uiFont(at: size)
    if view.markedTextRange == nil { draft.style(view) }
  }
}
