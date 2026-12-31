import Foundation

struct NoteSource {
  let text: String
  let editable: Bool
  let waitingForIndex: Bool
  let properties: [NoteProperty]
  let propertyError: String?
  let propertyOffset: Int
  let paragraphs: [ReadingRow]
  let headings: [Heading]
  let footnotes: [UInt32: FootnoteRows]
  let firstFootnote: Int?

  init(_ text: String, path: String, catalog: MobileCatalog, editable: Bool) {
    self.text = text
    self.editable = editable
    waitingForIndex = catalog.awaitingListing()
    let model = catalog.reader(current: path, source: text)
    properties = model.properties
    if model.propertyError != nil, let issue = propertyIssue(source: text) {
      propertyError = "Line \(issue.line) · \(issue.message)"
      let lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
      let index = Int(issue.line) - 1
      propertyOffset = lines.indices.contains(index) ? lines[index].endIndex.utf16Offset(in: text) : 0
    } else {
      propertyError = model.propertyError
      propertyOffset = 0
    }
    let paragraphs = ReadingRow.rows(model.blocks)
    self.paragraphs = paragraphs
    footnotes = FootnoteRows.index(paragraphs)
    firstFootnote = footnotes.values.compactMap(\.definition).min()
    let indices = paragraphs.indices.filter { paragraphs[$0].heading > 0 }
    headings = zip(indices, model.headings).map { Heading(id: $0, level: $1.level, title: $1.text) }
  }

  var missingImages: Int {
    paragraphs.lazy.flatMap(\.spans).count {
      if case .missing = $0.media { true } else { false }
    }
  }

  func position(_ index: Int, run: Int = 0, offset: Int = 0) -> Int {
    guard paragraphs.indices.contains(index) else { return 0 }
    let row = paragraphs[index]
    guard row.runs.indices.contains(run) else { return Int(row.block.sourceStart) }
    let span = row.runs[run]
    return min(Int(span.sourceStart) + offset, Int(span.sourceEnd))
  }

  /// The paragraph written at this place of the file. Footnotes are read after the text, so the
  /// paragraphs do not follow the file, and an inline note is written inside another paragraph.
  func paragraph(at offset: Int) -> Int? {
    let started = paragraphs.indices.filter { paragraphs[$0].block.sourceStart <= offset }
    let written = started.filter { offset < paragraphs[$0].block.sourceEnd }
    if let inner = written.max(by: { paragraphs[$0].block.sourceStart < paragraphs[$1].block.sourceStart }) { return inner }
    return started.max { left, right in
      let (left, right) = (paragraphs[left].block, paragraphs[right].block)
      return (left.sourceEnd, right.sourceStart) < (right.sourceEnd, left.sourceStart)
    }
  }
}

/// Where a footnote is read, and where the text first calls it.
struct FootnoteRows: Equatable {
  var definition: Int?
  var call: Int?

  static func index(_ paragraphs: [ReadingRow]) -> [UInt32: Self] {
    var notes: [UInt32: Self] = [:]
    for (row, paragraph) in paragraphs.enumerated() {
      for note in paragraph.spans.compactMap(\.footnote) {
        if note.definition { notes[note.number, default: Self()].definition = row }
        else if notes[note.number]?.call == nil { notes[note.number, default: Self()].call = row }
      }
    }
    return notes
  }
}

struct ReadingRow {
  let block: NoteBlock
  let listDepth: Int
  let quoteDepth: Int
  var prefix = ""
  var checkbox: Checkbox?

  var heading: UInt32 {
    if case .heading(let level, _) = block.content { return level }
    return 0
  }

  var previewText: String {
    switch block.content {
    case .code(_, let value): return value
    case .table(let headers, let rows):
      return ([headers] + rows.prefix(3)).map { cells in
        cells.map { $0.map(\.value).joined() }.joined(separator: " · ")
      }.joined(separator: "\n")
    default: return runs.map(\.value).joined()
    }
  }

  var runs: [NoteSpan] {
    switch block.content {
    case .heading(_, let spans), .paragraph(let spans): spans
    default: []
    }
  }

  var spans: [NoteSpan] {
    if case .table(let headers, let rows) = block.content { return ([headers] + rows).flatMap { $0.flatMap { $0 } } }
    return runs
  }

  static func rows(_ blocks: [NoteBlock]) -> [ReadingRow] {
    var rows: [Self] = []
    var lists: [UInt32: Counter] = [:]
    var quotes: Set<UInt32> = []
    var marker = ""
    var task: Checkbox?
    for block in blocks {
      lists = lists.filter { $0.key < block.depth }
      quotes = quotes.filter { $0 < block.depth }
      switch block.content {
      case .items(let start):
        lists[block.depth] = Counter(number: start)
      case .item(let checkbox):
        task = checkbox
        if let depth = lists.keys.max() { marker = lists[depth]?.next() ?? "" }
      case .quote:
        quotes.insert(block.depth)
      default:
        rows.append(Self(block: block, listDepth: lists.count, quoteDepth: quotes.count, prefix: marker, checkbox: task))
        marker = ""
        task = nil
      }
    }
    return rows
  }

  private struct Counter {
    var number: UInt64?

    mutating func next() -> String {
      guard let value = number else { return "•" }
      number = value &+ 1
      return "\(value)."
    }
  }
}

extension NoteSpan {
  var showsLinkArrow: Bool {
    guard case .external = link else { return false }
    return link?.url(target: target) != nil
  }
}

extension Destination {
  var path: String? {
    if case .local(let path) = self { return path }
    return nil
  }

  func url(target: String?) -> URL? {
    switch self {
    case .external(let raw):
      guard let url = URL(string: raw), ["https", "http"].contains(url.scheme?.lowercased()), url.host != nil
      else { return nil }
      return url
    case .loading(let name):
      var url = URLComponents()
      url.scheme = "datalith-waiting"
      url.path = "/" + name
      return url.url
    case .local(let path):
      var url = URLComponents()
      url.scheme = "datalith-reader"
      url.path = "/" + path
      if let target, let hash = target.firstIndex(of: "#") {
        let heading = String(target[target.index(after: hash)...])
        url.fragment = heading.removingPercentEncoding ?? heading
      }
      return url.url
    default: return nil
    }
  }
}
