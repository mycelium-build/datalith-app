import SwiftUI

struct ReadingMatches {
  static let title = -2
  static let properties = -1

  struct Match {
    let paragraph: Int
    let row: Int
    let column: Int
    let range: NSRange
  }

  private var results: [Match] = []
  private var current = 0

  init() {}

  init(_ query: String, document: OpenDocument) {
    guard !query.isEmpty, case .note(let note) = document.content else { return }
    func collect(_ text: String, _ paragraph: Int, _ row: Int = 0, _ column: Int = 0) {
      for range in TextMatches(query, in: text, options: [.caseInsensitive, .diacriticInsensitive]).ranges {
        results.append(Match(paragraph: paragraph, row: row, column: column, range: range))
      }
    }
    collect(document.entry.title, Self.title)
    for (row, property) in note.properties.enumerated() {
      collect(property.name, Self.properties, row, -1)
      for (column, item) in property.values.enumerated() {
        collect(item.displayText, Self.properties, row, column)
      }
    }
    for (index, paragraph) in note.paragraphs.enumerated() {
      switch paragraph.block.content {
      case .code(_, let value): collect(value, index)
      case .table(let headers, let rows):
        for (row, cells) in ([headers] + rows).enumerated() {
          for (column, cell) in cells.enumerated() {
            collect(cell.visibleText, index, row, column)
          }
        }
      default: collect(paragraph.runs.visibleText, index)
      }
    }
  }

  init(_ passage: Passage, document: OpenDocument) {
    var found = ReadingMatches(passage.query, document: document)
    if found.results.isEmpty { found = ReadingMatches(passage.excerpt, document: document) }
    // Search collapses whitespace between Markdown blocks in its snippets.
    let pattern = passage.snippet.split(whereSeparator: \.isWhitespace)
      .map { NSRegularExpression.escapedPattern(for: String($0)) }.joined(separator: #"\s+"#)
    if case .note(let note) = document.content, !pattern.isEmpty,
      let range = note.text.range(of: pattern, options: [.regularExpression, .caseInsensitive]) {
      let hit = note.text.range(of: passage.excerpt, options: [.caseInsensitive, .diacriticInsensitive], range: range)
      let start = NSRange(hit ?? range, in: note.text).location
      let row = note.paragraphs.lastIndex { Int($0.block.sourceStart) <= start } ?? 0
      if let index = found.results.firstIndex(where: { $0.paragraph >= row }) { found.current = index }
    }
    if let match = found.selected { results = [match] }
  }

  var count: String { results.isEmpty ? "0/0" : "\(current + 1)/\(results.count)" }
  var selected: Match? { results.indices.contains(current) ? results[current] : nil }

  mutating func move(_ step: Int) {
    guard !results.isEmpty else { return }
    current = (current + results.count + step) % results.count
  }

  func marks(_ paragraph: Int) -> ReadingMarks {
    ReadingMarks(matches: results.filter { $0.paragraph == paragraph },
      selected: selected?.paragraph == paragraph ? selected : nil)
  }
}

struct ReadingMarks {
  var matches: [ReadingMatches.Match] = []
  var selected: ReadingMatches.Match?

  func text(_ source: String, row: Int = 0, column: Int = 0) -> AttributedString {
    marked(AttributedString(source), row: row, column: column)
  }

  func marked(_ source: AttributedString, row: Int = 0, column: Int = 0, offset: Int = 0) -> AttributedString {
    var result = source
    for match in matches where match.row == row && match.column == column {
      let range = NSRange(location: match.range.location - offset, length: match.range.length)
      let active = selected?.row == row && selected?.column == column && selected?.range == match.range
      result.highlight(range, active: active)
    }
    return result
  }
}

extension AttributedString {
  mutating func highlight(_ range: NSRange, active: Bool = false) {
    guard range.location >= 0, range.length > 0, let bounds = Range(range, in: self) else { return }
    self[bounds].backgroundColor = active ? Colors.warning : Colors.highlight
    if active { self[bounds].foregroundColor = .black }
  }
}

extension NoteValue {
  var displayText: String {
    switch self {
    case .text(let value), .numeric(let value), .link(let value, _): value
    case .flag(let value): value ? "true" : "false"
    }
  }
}

extension Collection where Element == NoteSpan {
  var visibleText: String {
    map { span in
      if span.media != nil { return "\n" }
      if span.showsLinkArrow { return span.value + "↗" }
      return span.value
    }.joined()
  }
}

extension EnvironmentValues {
  @Entry var readingMarks = ReadingMarks()
}

extension View {
  func passageHighlight(_ active: Bool) -> some View {
    background {
      ZStack {
        if active {
          RoundedRectangle(cornerRadius: 4)
            .fill(Colors.accent.opacity(0.25))
            .padding(-Tokens.fib5)
            .transition(.opacity)
        }
      }
      .animation(active ? nil : .easeOut(duration: 0.687), value: active)
    }
  }
}
