import SwiftUI

struct NoteAnchor: Equatable {
  let offset: Int
  let y: CGFloat
}

struct BlockFrames: PreferenceKey {
  static let defaultValue: [Int: CGRect] = [:]
  static func reduce(value: inout [Int: CGRect], nextValue: () -> [Int: CGRect]) {
    value.merge(nextValue(), uniquingKeysWith: { first, _ in first })
  }
}

final class NotePosition {
  var visible: NoteAnchor?
  var returning: NoteAnchor?
  var scrollY: CGFloat = 0

  func update(_ frames: [Int: CGRect], viewport: CGRect, scroll: inout ScrollPosition) {
    if let target = returning, !frames.isEmpty {
      let offset = frames.keys.filter { $0 <= target.offset }.max() ?? frames.keys.min()
      if let offset, let frame = frames[offset] {
        returning = nil
        scroll.scrollTo(y: max(0, scrollY + frame.minY - target.y))
        return
      }
    }
    let candidates = frames.filter { $0.value.intersects(viewport) }
    let first =
      candidates.filter { $0.value.minY >= viewport.minY && $0.value.maxY <= viewport.maxY }
      .min { $0.key < $1.key } ?? candidates.min { $0.key < $1.key }
    visible = first.map { NoteAnchor(offset: $0.key, y: $0.value.minY) }
  }
}

struct NoteRequest: Equatable {
  let path: String
  let source: String
  let index: MobileCatalog?
  let generation: Int

  static func == (lhs: Self, rhs: Self) -> Bool {
    lhs.index === rhs.index && lhs.generation == rhs.generation
      && lhs.path.utf8.elementsEqual(rhs.path.utf8)
      && lhs.source.utf8.elementsEqual(rhs.source.utf8)
  }
}

private struct NoteRow: Identifiable {
  let block: NoteBlock
  let marker: String
  let checkbox: Checkbox?
  static let lastIndentedListLevel = 6
  static let lastIndentedQuoteLevel = 5
  let indent: Int
  let quotes: Int
  var id: UInt64 { UInt64(block.sourceStart) }

  static func rows(_ blocks: [NoteBlock]) -> [Self] {
    var numbers: [UInt32: UInt64] = [:]
    var lists: [UInt32] = []
    var quotes: [UInt32] = []
    var marker = ""
    var box: Checkbox?
    var result = [Self]()
    for block in blocks {
      lists.removeAll { $0 >= block.depth }
      quotes.removeAll { $0 >= block.depth }
      switch block.content {
      case .items(let start):
        numbers[block.depth] = start
        lists.append(block.depth)
        continue
      case .item(let checkbox):
        box = checkbox
        marker = "•"
        if let depth = lists.last, let number = numbers[depth] {
          marker = "\(number)."
          numbers[depth] = number &+ 1
        }
        continue
      case .quote(let label):
        quotes.append(block.depth)
        if label == nil { continue }
      default: break
      }
      result.append(
        Self(
          block: block, marker: marker, checkbox: box,
          indent: max(0, lists.count - 1), quotes: quotes.count))
      box = nil
      marker = ""
    }
    return result
  }
}

struct Reader: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.dynamicTypeSize) private var typeSize
  let source: String
  let place: NotePosition
  @Binding var position: ScrollPosition
  @State private var marked: UInt64?
  @State private var reading: ReaderModel?
  @State private var rows: [NoteRow] = []

  var body: some View {
    let request = NoteRequest(
      path: vault.current?.path ?? "", source: source,
      index: vault.catalog, generation: vault.generation)
    VStack(alignment: .leading, spacing: 0) {
      if let reading {
        content(reading)
      } else if vault.indexState == .error {
        Text(source).textSelection(.enabled)
      } else {
        ProgressView()
      }
    }.task(id: request) {
      guard let index = request.index else { return }
      let (model, lines) = await Task.detached {
        let model = index.reader(current: request.path, source: request.source)
        return (model, NoteRow.rows(model.blocks))
      }.value
      guard !Task.isCancelled else { return }
      reading = model
      rows = lines
    }
  }

  private func content(_ reading: ReaderModel) -> some View {
    VStack(alignment: .leading, spacing: Tokens.space4) {
      if reading.propertyError != nil { Text(text(key: .propertiesError)) }
      if !reading.properties.isEmpty {
        VStack(spacing: 0) {
          ForEach(reading.properties, id: \.name) { property in
            let layout =
              typeSize.isAccessibilitySize
              ? AnyLayout(VStackLayout(alignment: .leading))
              : AnyLayout(HStackLayout(alignment: .firstTextBaseline))
            layout {
              Text(property.name).foregroundStyle(.secondary)
              if !typeSize.isAccessibilitySize { Spacer() }
              Text(
                property.values.map { value in
                  switch value {
                  case .text(let s), .numeric(let s), .link(let s, _): return s
                  case .flag(let b): return String(b)
                  }
                }.joined(separator: ", "))
            }.frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
          }
        }.padding(.horizontal, Tokens.space4).font(fonts.interface.font(15)).background(
          Color(rgba: colors.surfaceSunken))
      }
      if rows.isEmpty { Text(text(key: .emptyMarkdown)).foregroundStyle(.secondary) }
      ForEach(rows) { row in
        HStack(alignment: .top, spacing: Tokens.space2) {
          if let box = row.checkbox {
            Text(box.checked ? "☑" : "☐")
          } else if !row.marker.isEmpty {
            Text(row.marker)
          }
          block(row.block.content)
        }
        .textSelection(.enabled)
        .padding(.leading, CGFloat(min(row.indent, NoteRow.lastIndentedListLevel)) * Tokens.space4)
        .padding(.leading, CGFloat(min(row.quotes, NoteRow.lastIndentedQuoteLevel)) * Tokens.space3)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .leading) {
          if row.quotes > 0 { Rectangle().fill(.secondary).frame(width: Tokens.focusWidth) }
        }
        .background(marked == row.id ? Color(rgba: colors.selection) : .clear)
        .background {
          GeometryReader { proxy in
            Color.clear.preference(
              key: BlockFrames.self, value: [Int(row.id): proxy.frame(in: .global)])
          }
        }
        .id(row.id)
      }
    }
    .scrollTargetLayout()
    .modifier(
      PassageScroll(position: $position, marked: $marked) {
        let text = source as NSString
        return rows.compactMap { row -> (UInt64, String)? in
          let range = NSRange(
            location: Int(row.id), length: Int(row.block.sourceEnd - row.block.sourceStart))
          guard NSMaxRange(range) <= text.length else { return nil }
          return (row.id, text.substring(with: range))
        }
      }
    )
    .tint(Color(rgba: colors.textLink))
    .environment(
      \.openURL,
      OpenURLAction { url in
        if url.scheme == "https" || url.scheme == "http" { return .systemAction }
        guard url.scheme == "vault", let target = url.host,
          let data = Data(base64Encoded: String(url.path().dropFirst())),
          let path = String(data: data, encoding: .utf8)
        else { return .discarded }
        if target == "local",
          let entry = vault.entries.first(where: { $0.path.utf8.elementsEqual(path.utf8) })
        {
          vault.select(entry)
        } else {
          vault.error = text(key: target == "loading" ? .indexing : .linkMissing) + path
        }
        return .handled
      })
  }

  @ViewBuilder private func block(_ content: BlockContent) -> some View {
    switch content {
    case .heading(let level, let parts): Heading(formatted(parts), level: level)
    case .paragraph(let parts):
      Text(formatted(parts)).font(fonts.reading.font()).lineSpacing(Tokens.space1)
    case .quote(let callout): Text(callout ?? "").bold()
    case .table(let headers, let rows):
      ScrollView(.horizontal) {
        Grid(alignment: .leading, horizontalSpacing: Tokens.space4, verticalSpacing: Tokens.space3)
        {
          ForEach(Array(([headers] + rows).enumerated()), id: \.offset) { i, line in
            GridRow {
              ForEach(line.indices, id: \.self) { j in
                Text(formatted(line[j])).font(fonts.reading.font(17, bold: i == 0))
                  .fixedSize(horizontal: true, vertical: false)
              }
            }
          }
        }.padding(Tokens.space3)
      }.background(Color(rgba: colors.surfaceSunken))
    case .code(_, let value):
      Text(value).font(fonts.code.font(15)).padding(Tokens.space3)
        .frame(maxWidth: .infinity, alignment: .leading).background(
          Color(rgba: colors.surfaceSunken))
    case .rule: Divider()
    default: EmptyView()
    }
  }

  private func link(_ destination: Destination) -> URL? {
    let target: String
    let kind: String
    switch destination {
    case .external(let url): return URL(string: url)
    case .local(let path):
      target = path
      kind = "local"
    case .missing(let path):
      target = path
      kind = "missing"
    case .loading(let path):
      target = path
      kind = "loading"
    case .failed(let path):
      target = path
      kind = "failed"
    }
    return URL(string: "vault://\(kind)/\(Data(target.utf8).base64EncodedString())")
  }

  private func formatted(_ parts: [NoteSpan]) -> AttributedString {
    var result = AttributedString()
    for run in parts {
      var part = AttributedString(run.value)
      var traits: InlinePresentationIntent = []
      if run.styles.contains(.strong) { traits.insert(.stronglyEmphasized) }
      if run.styles.contains(.emphasis) { traits.insert(.emphasized) }
      if !traits.isEmpty { part.inlinePresentationIntent = traits }
      if run.styles.contains(.code) {
        part.font = fonts.code.font(15)
        part.backgroundColor = Color(rgba: colors.surfaceSunken)
      }
      if let target = run.link {
        part.link = link(target)
        part.underlineStyle = .single
      }
      result.append(part)
    }
    return result
  }
}
