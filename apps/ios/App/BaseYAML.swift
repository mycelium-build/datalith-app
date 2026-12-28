import SwiftUI

struct YAMLDraft: Codable {
  let original: String
  let text: String
}

struct BaseYAML: View {
  let entry: Entry
  @State private var original: String
  @Environment(\.scenePhase) private var phase
  @Binding private var conflict: Bool
  let stored: FileDraft<YAMLDraft>
  let save: (BaseChange) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var draft: YAMLText
  @State private var discard = false

  init(entry: Entry, original: String, data: BaseSnapshot?, stored: FileDraft<YAMLDraft>,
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
      VStack(alignment: .leading, spacing: Tokens.fib8) {
        YAMLSource(draft: draft)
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
          else { stored.save(YAMLDraft(original: original, text: draft.text)) }
        }
      }
      .alert("“\(entry.title)” changed elsewhere", isPresented: $conflict) {
        Button("Keep Both") { save(.copy(entry, draft.text)) }
        Button("Use the Other Version", role: .destructive) { save(.reload) }
        Button("Keep Writing", role: .cancel) {}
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
  var showIssue: Bool { words.isEmpty || errorLine != current }
  private var errorLine: Int? { issue.map { max(0, Int($0.line) - 1) } }

  init(_ text: String, index: Int, properties: [String]) {
    self.text = text
    self.properties = (properties + ["title", "author", "status", "rating", "pages", "progress", "cover",
      "file.name", "file.tags", "file.links", "file.backlinks", "file.mtime", "file.ctime", "file.size",
      "formula.completion", "formula.score"]).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    let issue = validateBase(source: text)
    self.issue = issue
    let lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).map(String.init)
    let line = issue.map { max(0, Int($0.line) - 1) } ?? YAMLLine.viewLine(index, in: lines)
    start = NSMaxRange(Self.lineRange(line, in: text))
  }

  func textViewDidChangeSelection(_ view: UITextView) {
    guard view.markedTextRange == nil, view.selectedRange.location != NSNotFound else { return }
    let raw = view.text as NSString
    let cursor = view.selectedRange.location
    current = raw.substring(to: cursor).filter(\.isNewline).count
    guard view.selectedRange.length == 0, cursor == NSMaxRange(Self.lineRange(current, in: view.text)) else {
      words = []
      return
    }
    let lines = view.text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).map { YAMLLine(String($0)) }
    guard lines.indices.contains(current) else { words = []; return }
    let line = lines[current]
    prefix = (line.key == nil ? line.text : line.value).utf16.count
    words = line.suggestions(in: lines, at: current, properties: properties)
  }

  func accept(_ word: String) {
    guard let view, view.selectedRange.location >= prefix else { return }
    view.selectedRange = NSRange(location: view.selectedRange.location - prefix, length: prefix)
    view.insertText(word)
  }

  private func beforeCursor(_ view: UITextView) -> (Int, YAMLLine) {
    let source = view.text as NSString
    let cursor = view.selectedRange.location
    let start = source.lineRange(for: NSRange(location: cursor, length: 0)).location
    return (start, YAMLLine(source.substring(with: NSRange(location: start, length: cursor - start))))
  }

  func punctuation(_ token: String) {
    guard let view else { return }
    if token == ":" { view.insertText(": "); return }
    let selection = view.selectedRange
    let (start, line) = beforeCursor(view)
    let offset = start + line.indent.count
    let remove = (view.text as NSString).substring(from: offset).hasPrefix("- ")
    view.selectedRange = NSRange(location: offset, length: remove ? 2 : 0)
    view.insertText(remove ? "" : "- ")
    view.selectedRange = NSRange(location: max(offset, selection.location + (remove ? -2 : 2)), length: 0)
  }

  func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText input: String) -> Bool {
    guard input == "\n", view.markedTextRange == nil else { return true }
    let (start, line) = beforeCursor(view)
    if line.dash && line.text.isEmpty {
      view.selectedRange = NSRange(location: start, length: NSMaxRange(range) - start)
      view.insertText(String(line.indent.dropFirst(2)))
    } else {
      let ending = text.contains("\r\n") ? "\r\n" : "\n"
      guard !line.continuation.isEmpty || ending != "\n" else { return true }
      view.insertText(ending + line.continuation)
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

private struct YAMLLine {
  let indent: String
  let dash: Bool
  let text: String
  var key: String?
  var value = ""
  var depth: Int { indent.count + (dash ? 2 : 0) }
  var blank: Bool { text.isEmpty || text.hasPrefix("#") }

  init(_ line: String) {
    indent = String(line.prefix(while: { $0 == " " }))
    let rest = line.dropFirst(indent.count)
    dash = rest.hasPrefix("- ") || rest == "-"
    text = String(rest.dropFirst(dash ? 2 : 0))
    if let pair = text.wholeMatch(of: /([^\s:'"#][^:'"#]*):(?=\s|$)\s*(.*)/) {
      key = String(pair.1)
      value = String(pair.2)
    }
  }

  var continuation: String {
    if let key, value.isEmpty {
      let list = ["views", "order", "sort", "and", "or"].contains(key)
      return String(repeating: " ", count: depth + 2) + (list ? "- " : "")
    }
    if dash && key == nil { return indent + "- " }
    return String(repeating: " ", count: depth)
  }

  static func viewLine(_ index: Int, in lines: [String]) -> Int {
    guard let root = lines.firstIndex(where: { $0.hasPrefix("views:") }) else { return 0 }
    var remaining = index
    var level: Int?
    for i in lines.indices.dropFirst(root + 1) {
      let line = YAMLLine(lines[i])
      if line.blank { continue }
      if !line.dash && line.indent.isEmpty { break }
      if !line.dash { continue }
      if level == nil { level = line.depth }
      if line.depth == level {
        if remaining == 0 { return i }
        remaining -= 1
      }
    }
    return 0
  }

  private static let keys = [
    "root": "filters formulas summaries properties views",
    "views": "type name filters limit order sort groupBy summaries markers indentProperties separators rowHeight image imageFit imageAspectRatio cardSize bodyHeight columnWidth display physics classes",
    "sort": "property direction", "groupBy": "property direction", "properties": "displayName",
    "filters": "and or not"
  ]
  private static let values = [
    "type": ["table", "list", "cards", "kanban", "graph"], "direction": ["ASC", "DESC"],
    "markers": ["bullets", "numbers", "none"], "rowHeight": ["short", "medium", "tall", "extra tall"],
    "imageFit": ["cover", "contain"], "indentProperties": ["true", "false"], "image": ["cover"]
  ]

  private func container(_ lines: [YAMLLine], _ index: Int) -> String {
    if depth == 0 { return "root" }
    var level = depth
    for line in lines.prefix(index).reversed() where line.depth < level {
      guard let key = line.key, line.value.isEmpty || line.value.hasPrefix("#") else { continue }
      if key == "order" || Self.keys[key] != nil { return key }
      level = line.depth
    }
    return ""
  }

  private func usedKeys(_ lines: [YAMLLine], _ index: Int) -> Set<String> {
    var used: Set<String> = []
    for step in [-1, 1] {
      if step < 0 && dash { continue }
      var i = index + step
      while lines.indices.contains(i) {
        let line = lines[i]
        i += step
        if line.blank { continue }
        if line.depth < depth || (step > 0 && line.dash && line.depth == depth) { break }
        if line.depth != depth { continue }
        if let key = line.key { used.insert(key) }
        if line.dash { break }
      }
    }
    return used
  }

  func suggestions(in lines: [YAMLLine], at index: Int, properties: [String]) -> [String] {
    let parent = container(lines, index)
    let choices: [String]
    if let key {
      guard text.contains(": "), parent != "properties" else { return [] }
      choices = key == "property" ? properties : Self.values[key, default: []]
    } else if parent == "order" {
      choices = dash ? properties : []
    } else {
      let used = usedKeys(lines, index)
      choices = Self.keys[parent, default: ""].split(separator: " ").map(String.init)
        .filter { !used.contains($0) }.map { $0 + ": " }
    }
    let prefix = key == nil ? text : value
    return Array(choices.filter { $0.lowercased().hasPrefix(prefix.lowercased()) && $0 != prefix }.prefix(12))
  }
}
