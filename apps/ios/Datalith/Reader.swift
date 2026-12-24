import SwiftUI

struct NoteAnchor: Equatable {
  let offset: Int
  let y: CGFloat
}

extension NoteAnchor {
  static func sourceOffset(in source: String, spans: [NoteSpan], hit: Int) -> Int? {
    guard hit >= 0 else { return nil }
    var cursor = hit
    for span in spans {
      let length = span.value.utf16.count
      if cursor >= length { cursor -= length; continue }
      guard span.link == nil, span.media == nil else { return nil }
      return sourceOffset(
        in: source, start: span.sourceStart, end: span.sourceEnd, display: span.value, hit: cursor)
    }
    return nil
  }

  static func sourceOffset(in source: String, start: UInt32, end: UInt32, display: String, hit: Int)
    -> Int?
  {
    let raw = source as NSString
    guard let range = NSRange(sourceStart: start, sourceEnd: end, limit: raw.length),
      (0..<display.utf16.count).contains(hit) else { return nil }
    let exact = raw.range(of: display, options: .literal, range: range)
    if exact.location != NSNotFound {
      return raw.rangeOfComposedCharacterSequence(at: exact.location + hit).location
    }
    // Markdown escapes and CRLF can change the number of visible UTF-16 units.
    var remaining = range
    var offset = 0
    for character in display {
      let value = String(character)
      let found = raw.range(of: value, options: .literal, range: remaining)
      offset += value.utf16.count
      if found.location == NSNotFound {
        if hit < offset { return remaining.location }
        continue
      }
      if hit < offset { return found.location }
      remaining = NSRange(location: NSMaxRange(found), length: NSMaxRange(range) - NSMaxRange(found))
    }
    return nil
  }
}

extension Text.Layout {
  func noteHit(at point: CGPoint, in display: String) -> NoteAnchor? {
    guard let first = flatMap({ $0 }).flatMap(\.characterIndices).min() else { return nil }
    let text = display as NSString
    var start = 0
    for (number, line) in enumerated() {
      // Text.Layout starts a fresh index after an explicit break, but not a soft wrap.
      if number > 0 && (line.isEmpty || line.flatMap(\.characterIndices).min() == first) {
        start = NSMaxRange(text.lineRange(for: NSRange(location: start, length: 0)))
      }
      for run in line where run.typographicBounds.rect.contains(point) {
        for glyph in run where glyph.typographicBounds.rect.contains(point) {
          guard let index = glyph.characterIndices.first else { return nil }
          let hit = start + first.distance(to: index)
          guard hit < text.length else { return nil }
          return NoteAnchor(offset: hit, y: glyph.typographicBounds.rect.minY)
        }
      }
    }
    return nil
  }
}

private struct WriteOnTap: ViewModifier {
  let display: String
  let write: ((Int, CGFloat) -> Void)?
  private final class HitTest {
    var layout: Text.Layout?
    var top: CGFloat = 0
  }
  @State private var hitTest = HitTest()

  @ViewBuilder func body(content: Content) -> some View {
    if let write {
      content
        .onPreferenceChange(Text.LayoutKey.self) { hitTest.layout = $0.first?.layout }
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { hitTest.top = $0 }
        .simultaneousGesture(
          SpatialTapGesture(count: 2).exclusively(before: SpatialTapGesture())
            .onEnded { event in
              guard case .second(let tap) = event, let layout = hitTest.layout else { return }
              guard let hit = layout.noteHit(at: tap.location, in: display) else { return }
              write(hit.offset, hitTest.top + hit.y)
            })
    } else {
      content
    }
  }
}

extension View {
  func writeOnTap(_ display: String, _ write: ((Int, CGFloat) -> Void)?) -> some View {
    modifier(WriteOnTap(display: display, write: write))
  }
}

struct ReadingBlock: Equatable {
  let frame: CGRect
  let lines: [Int: CGFloat]
}

struct BlockFrames: PreferenceKey {
  static let defaultValue: [Int: ReadingBlock] = [:]
  static func reduce(value: inout [Int: ReadingBlock], nextValue: () -> [Int: ReadingBlock]) {
    value.merge(nextValue(), uniquingKeysWith: { first, _ in first })
  }
}

private struct ReadingLines: PreferenceKey {
  static let defaultValue: [Int: CGFloat] = [:]
  static func reduce(value: inout [Int: CGFloat], nextValue: () -> [Int: CGFloat]) {
    if value.isEmpty { value = nextValue() }
  }
}

struct ReadingRow: ViewModifier {
  let id: Int

  func body(content: Content) -> some View {
    content.backgroundPreferenceValue(ReadingLines.self) { lines in
      GeometryReader { proxy in
        let block = ReadingBlock(frame: proxy.frame(in: .named("reading")), lines: lines)
        Color.clear.preference(key: BlockFrames.self, value: [id: block])
      }
    }
  }
}

struct ReadingSpot {
  let row: Int
  let line: Int
  let inset: CGFloat
  let y: CGFloat
}

@Observable final class PagePlace {
  var options = TaskOptions()
  var collapsed: Set<UInt64> = []
  @ObservationIgnored var spot: ReadingSpot?
  @ObservationIgnored var baseView: String?
  @ObservationIgnored var baseOffsets: [String?: [Int?: CGPoint]] = [:]
}

final class NotePosition {
  var visible: NoteAnchor?
  var returning: NoteAnchor?
  var scrollY: CGFloat = 0
  private var blocks: [Int: ReadingBlock] = [:]
  private var restoring: ReadingSpot?
  var requestedY: CGFloat?
  private var width: CGFloat?

  func layout(_ frames: [Int: ReadingBlock], page: PagePlace, tasks: Bool,
              viewport: CGRect, scroll: inout ScrollPosition) {
    guard !frames.isEmpty else { return }
    let nextWidth = frames.values.first?.frame.width
    if width != nextWidth {
      restoring = page.spot
      width = nextWidth
    }
    blocks = frames
    if let target = returning {
      let offset = frames.keys.filter { $0 <= target.offset }.max() ?? frames.keys.min()
      if let offset, let block = frames[offset] {
        returning = nil
        restoring = nil
        scroll.scrollTo(y: max(0, block.frame.minY + viewport.minY - target.y))
        return
      }
    }
    if let target = restoring {
      guard let block = frames[target.row] else {
        // Lazy task rows are measured only after scrolling into their neighbourhood.
        if tasks { scroll.scrollTo(y: target.y) }
        return
      }
      let line = block.lines.keys.filter { $0 <= target.line }.max() ?? 0
      let y = block.frame.minY + (block.lines[line] ?? 0) - target.inset
      if target.line == 0 || !block.lines.isEmpty { restoring = nil }
      scroll.scrollTo(y: max(0, y))
      requestedY = max(0, y)
      return
    }
    remember(page, viewport: viewport)
  }

  func remember(_ page: PagePlace, viewport: CGRect) {
    guard restoring == nil, !blocks.isEmpty else { return }
    // Rotation produces several widths. An earlier scroll can land after the
    // next layout, when its offset would identify a different paragraph.
    if let requestedY, abs(scrollY - requestedY) >= 1 { return }
    requestedY = nil
    let first = blocks.filter { $0.value.frame.maxY > scrollY }
      .min { $0.value.frame.minY < $1.value.frame.minY }
    guard let (id, block) = first else { return }
    let top = block.frame.minY - scrollY
    visible = NoteAnchor(offset: id, y: viewport.minY + top)
    let line = block.lines.filter { $0.value + top <= 0 }.max { $0.key < $1.key }
    page.spot = scrollY <= 0 ? nil : ReadingSpot(
      row: id, line: line?.key ?? 0, inset: top + (line?.value ?? 0), y: scrollY)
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

struct NoteRow: Identifiable {
  let block: NoteBlock
  let marker: String
  let checkbox: Checkbox?
  static let lastIndentedListLevel = 6
  static let lastIndentedQuoteLevel = 5
  let indent: Int
  let quotes: Int
  var id: UInt64 { UInt64(block.sourceStart) }

  var label: String {
    if case .paragraph(let parts) = block.content { return parts.map(\.value).joined() }
    return marker
  }

  static func rows(_ blocks: [NoteBlock]) -> [Self] {
    var numbers: [UInt32: UInt64] = [:]
    var lists: [UInt32] = []
    var quotes: [UInt32] = []
    var marker = ""
    var box: Checkbox?
    var result = [Self]()
    var callout: String?
    for var block in blocks {
      if let label = callout, case .paragraph(var spans) = block.content {
        let prefix = "[!\(label)]"
        if spans.map(\.value).joined().hasPrefix(prefix) {
          var count = prefix.count
          while count > 0, !spans.isEmpty {
            let removed = min(count, spans[0].value.count)
            spans[0].value.removeFirst(removed)
            count -= removed
            if spans[0].value.isEmpty { spans.removeFirst() }
          }
          if !spans.isEmpty { spans[0].value = String(spans[0].value.drop(while: \.isWhitespace)) }
          block.content = .paragraph(spans: spans)
        }
      }
      callout = nil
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
        callout = label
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
  @Environment(\.noteQuery) private var query
  let source: String
  @Binding var position: ScrollPosition
  @State private var rendered: NoteRequest?
  @State private var haptic = 0
  @State private var media = NSCache<NSString, UIImage>()
  let visible: Bool
  @State private var reading: ReaderModel?
  @State private var rows: [NoteRow] = []

  var body: some View {
    let request = NoteRequest(
      path: vault.current?.path ?? "", source: source,
      index: vault.catalog, generation: vault.generation)
    VStack(alignment: .leading, spacing: 0) {
      if let reading, let rendered, rendered.path.utf8.elementsEqual(request.path.utf8),
        rendered.index === request.index
      {
        content(reading, rendered: rendered)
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
      if rendered?.index !== request.index || rendered?.generation != request.generation {
        media = NSCache()
        media.totalCostLimit = 32 * 1024 * 1024
      }
      rendered = request
      reading = model
      rows = lines
    }
  }

  private func content(_ reading: ReaderModel, rendered: NoteRequest) -> some View {
    VStack(alignment: .leading, spacing: Tokens.space4) {
      if let error = reading.propertyError {
        VStack(alignment: .leading) {
          Text(text(key: .propertiesError)).bold()
          Text(error)
        }.textSelection(.enabled)
      }
      if !reading.properties.isEmpty {
        VStack(spacing: 0) {
          ForEach(reading.properties, id: \.name) { property in
            let layout =
              typeSize.isAccessibilitySize
              ? AnyLayout(VStackLayout(alignment: .leading))
              : AnyLayout(HStackLayout(alignment: .firstTextBaseline))
            layout {
              FindText(AttributedString(property.name)) { Text($0).foregroundStyle(.secondary) }
              if !typeSize.isAccessibilitySize { Spacer() }
              FindText(propertyText(property)) { Text($0).textSelection(.enabled) }
            }.frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
          }
        }.padding(.horizontal, Tokens.space4).font(fonts.interface.font(15)).background(
          Color(rgba: colors.surfaceSunken))
      }
      if rows.isEmpty { Text(text(key: .emptyMarkdown)).foregroundStyle(.secondary) }
      ForEach(rows) { row in
        HStack(alignment: .top, spacing: Tokens.space2) {
          if let box = row.checkbox {
            Toggle(row.label, isOn: Binding(get: { box.checked }, set: { _ in
              vault.tickCheckbox(box, rendered: rendered) { haptic += 1 }
            })).toggleStyle(SquareToggle()).accessibilityLabel(row.label)
              .disabled(vault.busy || vault.readOnly)

          } else if !row.marker.isEmpty {
            Text(row.marker)
          }
          block(row.block, rendered: rendered)
            .frame(minHeight: row.checkbox == nil ? 0 : Tokens.rowIos, alignment: .leading)
        }
        .textSelection(.enabled)
        .padding(.leading, CGFloat(min(row.indent, NoteRow.lastIndentedListLevel)) * Tokens.space4)
        .padding(.leading, CGFloat(min(row.quotes, NoteRow.lastIndentedQuoteLevel)) * Tokens.space3)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .leading) {
          if row.quotes > 0 { Rectangle().fill(.secondary).frame(width: Tokens.focusWidth) }
        }
        .modifier(ReadingRow(id: Int(row.id)))
        .id(row.id)
      }
    }
    .sensoryFeedback(.selection, trigger: haptic)
    .scrollTargetLayout()
    .modifier(
      PassageScroll(position: $position) {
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
        guard rendered.path.utf8.elementsEqual((vault.current?.path ?? "").utf8),
          rendered.index === vault.catalog, vault.source.utf8.elementsEqual(rendered.source.utf8) else { return .discarded }
        if ["https", "http"].contains(url.scheme?.lowercased()) { return .systemAction }
        guard url.scheme == "vault", let target = url.host,
          let data = Data(base64Encoded: String(url.path().dropFirst())),
          let path = String(data: data, encoding: .utf8)
        else { return .discarded }
        if target == "local",
          let entry = vault.entries.first(where: { $0.path.utf8.elementsEqual(path.utf8) })
        {
          vault.select(entry)
        } else {
          switch target {
          case "loading": vault.error = text(key: .indexing)
          case "failed": vault.error = text(key: .unavailable)
          default: vault.error = text(key: .linkMissing) + path
          }
        }
        return .handled
      })
  }

  private func propertyText(_ property: NoteProperty) -> AttributedString {
    var result = AttributedString(property.list ? "[" : "")
    for (index, value) in property.values.enumerated() {
      if index > 0 { result.append(AttributedString(", ")) }
      switch value {
      case .text(let s), .numeric(let s): result.append(AttributedString(s))
      case .flag(let b): result.append(AttributedString(String(b)))
      case .link(let s, let target):
        var run = AttributedString(s)
        run.link = link(target)
        run.underlineStyle = .single
        result.append(run)
      }
    }
    if property.list { result.append(AttributedString("]")) }
    return result
  }

  private func write(_ rendered: NoteRequest, offset: Int?, y: CGFloat) {
    guard query == nil, !vault.busy, !vault.readOnly, !vault.composing, !vault.drawer,
      let offset, let current = vault.current, current.icon == "note",
      rendered.path.utf8.elementsEqual(current.path.utf8), rendered.index === vault.catalog,
      rendered.source.utf8.elementsEqual(vault.source.utf8) else { return }
    vault.beginEditing(near: NoteAnchor(offset: offset, y: y))
  }

  private func action(_ parts: [NoteSpan], rendered: NoteRequest, table: Bool)
    -> ((Int, CGFloat) -> Void)?
  {
    guard !vault.readOnly, !table || !parts.contains(where: { $0.link != nil }) else { return nil }
    return { hit, y in
      write(rendered, offset: NoteAnchor.sourceOffset(in: rendered.source, spans: parts, hit: hit), y: y)
    }
  }

  @ViewBuilder private func inlineContent<Label: View>(
    _ parts: [NoteSpan], rendered: NoteRequest, table: Bool = false, codeSize: CGFloat = 15,
    @ViewBuilder label: @escaping (AttributedString, ((Int, CGFloat) -> Void)?) -> Label
  ) -> some View {
    if parts.contains(where: { $0.media != nil }) {
      VStack(alignment: .leading, spacing: Tokens.space2) {
        ForEach(parts.indices, id: \.self) { i in
          if let destination = parts[i].media {
            NoteImage(
              destination: destination, label: parts[i].value, request: rendered, cache: media,
              noteVisible: visible)
              .frame(width: table ? Tokens.space12 : nil)
              .id(ImageKey(destination: destination, cache: ObjectIdentifier(media)))
          } else if i == 0 || parts[i - 1].media != nil {
            let run = parts[i...].prefix { $0.media == nil }
            FindText(formatted(Array(run), codeSize: codeSize)) {
              label($0, action(Array(run), rendered: rendered, table: table))
            }
          }
        }
      }
    } else {
      FindText(formatted(parts, codeSize: codeSize)) {
        label($0, action(parts, rendered: rendered, table: table))
      }
    }
  }

  @ViewBuilder private func block(_ block: NoteBlock, rendered: NoteRequest) -> some View {
    switch block.content {
    case .heading(let level, let parts):
      inlineContent(parts, rendered: rendered, codeSize: 17) { Heading($0, level: level, write: $1) }
    case .paragraph(let parts):
      inlineContent(parts, rendered: rendered) {
        Text($0).font(fonts.reading.font()).lineSpacing(Tokens.space1).writeOnTap(String($0.characters), $1)
      }
    case .quote(let callout):
      FindText(AttributedString(callout ?? "")) { Text($0).bold() }.foregroundStyle(Color(rgba: colors.textLink))
    case .table(let headers, let rows):
      ScrollView(.horizontal) {
        Grid(alignment: .leading, horizontalSpacing: Tokens.space4, verticalSpacing: Tokens.space3)
        {
          ForEach(Array(([headers] + rows).enumerated()), id: \.offset) { i, line in
            GridRow {
              ForEach(line.indices, id: \.self) { j in
                inlineContent(line[j], rendered: rendered, table: true) {
                  Text($0).font(fonts.reading.font(17, bold: i == 0))
                    .fixedSize(horizontal: true, vertical: false).writeOnTap(String($0.characters), $1)
                }
              }
            }
          }
        }.padding(Tokens.space3)
      }.background(Color(rgba: colors.surfaceSunken))
    case .code(_, let value):
      FindText(AttributedString(value)) { Text($0).font(fonts.code.font(15)) }
        .writeOnTap(value, vault.readOnly ? nil : { hit, y in
          write(rendered, offset: NoteAnchor.sourceOffset(
            in: rendered.source, start: block.sourceStart, end: block.sourceEnd,
            display: value, hit: hit), y: y)
        })
        .padding(Tokens.space3)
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
    case .external(let url):
      guard let target = URL(string: url), let scheme = target.scheme?.lowercased(),
        scheme == "http" || scheme == "https" else { return nil }
      return target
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

  private func formatted(_ parts: [NoteSpan], codeSize: CGFloat) -> AttributedString {
    var result = AttributedString()
    for run in parts {
      var part = AttributedString(run.value)
      var traits: InlinePresentationIntent = []
      if run.styles.contains(.strong) { traits.insert(.stronglyEmphasized) }
      if run.styles.contains(.emphasis) { traits.insert(.emphasized) }
      if !traits.isEmpty { part.inlinePresentationIntent = traits }
      if run.styles.contains(.code) {
        part.font = fonts.code.font(codeSize)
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

extension Vault {
  func tickCheckbox(_ box: Checkbox, rendered: NoteRequest, success: @escaping () -> Void) {
    guard !editing, !readOnly, let current, current.path.utf8.elementsEqual(rendered.path.utf8),
      rendered.index === catalog, source.utf8.elementsEqual(rendered.source.utf8),
      let next = toggleCheckbox(source: rendered.source, offset: box.offset)
    else { return }
    save({ _ in next }, success: success)
  }
}

private struct ImageKey: Hashable {
  let destination: Destination
  let cache: ObjectIdentifier
}

struct NoteImage: View {
  let destination: Destination
  let label: String
  let request: NoteRequest
  let cache: NSCache<NSString, UIImage>
  let noteVisible: Bool
  @Environment(\.scenePhase) private var phase
  var cover: BaseCardLayout? = nil
  @Environment(\.openURL) private var openURL
  @State private var ratio: CGFloat?
  @State private var bitmap: UIImage?
  @State private var failed = false
  @State private var preview = false
  @State private var visible = false
  @Environment(\.colors) private var colors

  private var external: URL? {
    guard case .external(let raw) = destination else { return nil }
    guard let url = URL(string: raw), ["http", "https"].contains(url.scheme?.lowercased()),
      url.host?.isEmpty == false, url.user == nil, url.password == nil else { return nil }
    return url
  }

  private var permitted: Bool {
    switch destination {
    case .external:
      return RemoteImage.permitted(external, noteVisible: noteVisible, cover: cover != nil)
    default: return true
    }
  }

  private var placeholder: some View {
    Button {
      if let url = external, !permitted {
        openURL(url)
      } else {
        failed = false
      }
    } label: {
      VStack {
        if failed { Text(text(key: .imageUnavailable)) }
        if !label.isEmpty { Text(label) }
        if let host = external?.host { Text(host).foregroundStyle(.secondary) }
        if !failed && label.isEmpty && external?.host == nil { Text(text(key: .imageUnavailable)) }
      }
      .padding(.vertical, Tokens.space4)
      .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
      .background(Color(rgba: colors.surfaceSunken))
    }.buttonStyle(.plain)
  }

  var body: some View {
    Group {
      if let bitmap {
        Button { preview = true } label: {
          let image = Image(uiImage: bitmap).resizable().accessibilityLabel(label)
          if let cover {
            Color(rgba: colors.surfaceSunken)
              .aspectRatio(CGFloat(cover.aspectRatio), contentMode: .fit)
              .overlay { image.aspectRatio(contentMode: cover.contain ? .fit : .fill) }
              .clipped().contentShape(Rectangle())
          } else {
            image.scaledToFit()
          }
        }.buttonStyle(.plain)
        .fullScreenCover(isPresented: $preview) {
          NavigationStack {
            Image(uiImage: bitmap).resizable().scaledToFit().accessibilityLabel(label)
              .frame(maxWidth: .infinity, maxHeight: .infinity)
              .background(Color(rgba: colors.surface).ignoresSafeArea())
              .gesture(DragGesture().onEnded { drag in
                if drag.translation.height > max(Tokens.rowIos, abs(drag.translation.width)) {
                  preview = false
                }
              })
              .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                  Button { preview = false } label: { commandLabel(.close, "close") }
                    .tint(Color(rgba: colors.text))
                }
              }
          }
        }
      } else if !permitted || failed {
        placeholder
      } else if let cover {
        Color(rgba: colors.surfaceSunken).aspectRatio(CGFloat(cover.aspectRatio), contentMode: .fit)
      } else if let ratio {
        Color.clear.aspectRatio(ratio, contentMode: .fit)
      } else {
        ProgressView().frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
      }
    }
    .onScrollVisibilityChange(threshold: 0.01) { visible = $0 }
    .task(id: visible && permitted && !failed && phase == .active) {
      guard visible, permitted, !failed, phase == .active else {
        if !preview { bitmap = nil }
        return
      }
      guard let index = request.index else { return }
      let key = "\(destination)" as NSString
      if let cached = cache.object(forKey: key) {
        ratio = cached.size.width / cached.size.height
        bitmap = cached
        return
      }
      let image = await Self.load(destination, catalog: index)
      guard !Task.isCancelled else { return }
      if let image, let cg = image.cgImage {
        ratio = image.size.width / image.size.height
        cache.setObject(image, forKey: key, cost: cg.bytesPerRow * cg.height)
        bitmap = image
      } else { failed = true }
    }
  }

  static func load(_ destination: Destination, catalog: MobileCatalog) async -> UIImage? {
    let bytes: Data
    switch destination {
    case .local(let path):
      guard let data = await Task.detached(operation: { try? catalog.imageBytes(path: path) }).value
      else { return nil }
      bytes = data
    case .external(let string):
      guard let url = URL(string: string),
        let data = try? await RemoteImage.fetch(url)
      else { return nil }
      bytes = data
    default: return nil
    }
    guard !Task.isCancelled, bytes.count <= RemoteImage.byteLimit else { return nil }
    return await Task.detached {
      let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceThumbnailMaxPixelSize: 2048,
      ]
      guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        let width = properties[kCGImagePropertyPixelWidth] as? Int,
        let height = properties[kCGImagePropertyPixelHeight] as? Int,
        RemoteImage.canDecode(width: width, height: height),
        let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
      else { return nil }
      return UIImage(cgImage: image)
    }.value
  }
}

final class RemoteImage: NSObject, URLSessionTaskDelegate {
  static let byteLimit = 12 * 1024 * 1024

  static func permitted(_ url: URL?, noteVisible: Bool, cover: Bool) -> Bool {
    guard noteVisible, !cover, let url else { return false }
    return request(url) != nil
  }

  static func canDecode(width: Int, height: Int) -> Bool {
    (1...16384).contains(width) && (1...16384).contains(height) && width * height <= 40_000_000
  }

  static func request(_ url: URL) -> URLRequest? {
    guard url.scheme?.lowercased() == "https", url.host?.isEmpty == false,
      url.user == nil, url.password == nil else { return nil }
    var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12)
    request.httpShouldHandleCookies = false
    request.setValue("image/*", forHTTPHeaderField: "Accept")
    request.setValue("*", forHTTPHeaderField: "Accept-Language")
    request.setValue("Image", forHTTPHeaderField: "User-Agent")
    return request
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest
  ) async -> URLRequest? {
    request.url.flatMap(Self.request)
  }

  static func fetch(_ url: URL) async throws -> Data {
    guard let request = request(url) else { throw VaultError.Unavailable }
    let config = URLSessionConfiguration.ephemeral
    config.urlCache = nil
    config.urlCredentialStorage = nil
    config.httpShouldSetCookies = false
    config.httpCookieStorage = nil
    config.httpCookieAcceptPolicy = .never
    config.timeoutIntervalForResource = 20
    let session = URLSession(configuration: config)
    defer { session.invalidateAndCancel() }
    let (stream, response) = try await session.bytes(for: request, delegate: RemoteImage())
    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
      http.expectedContentLength <= byteLimit
    else { throw VaultError.Unavailable }
    var data = Data()
    for try await byte in stream {
      guard data.count < byteLimit else { throw VaultError.Unavailable }
      data.append(byte)
    }
    return data
  }
}

private struct NoteMatch: Equatable {
  let text: UUID
  let offset: Int
  let y: CGFloat
}

private struct NoteMatches: PreferenceKey {
  static let defaultValue: [NoteMatch] = []
  static func reduce(value: inout [NoteMatch], nextValue: () -> [NoteMatch]) {
    value.append(contentsOf: nextValue())
  }
}

struct NoteFind: ViewModifier {
  @Environment(\.colors) private var colors
  @Binding var presented: Bool
  @Binding var position: ScrollPosition
  @FocusState private var focused: Bool
  @State private var query = ""
  @State private var matches: [NoteMatch] = []
  @State private var index = 0

  private func move(_ step: Int) {
    guard !matches.isEmpty else { return }
    index = (index + step + matches.count) % matches.count
    position.scrollTo(y: max(0, matches[index].y - Tokens.space6))
  }

  func body(content: Content) -> some View {
    content
      .environment(\.noteQuery, presented ? query : nil)
      .environment(\.noteMatch, matches.indices.contains(index) ? matches[index] : nil)
      .onPreferenceChange(NoteMatches.self) { hits in
        matches = hits
        if index >= hits.count { index = 0 }
        move(0)
      }
      .onChange(of: query) {
        index = 0
        if !query.isEmpty { move(0) }
      }
      .onChange(of: presented) { if !presented { query = "" } }
      .safeAreaInset(edge: .bottom, spacing: 0) {
        if presented {
          HStack(spacing: Tokens.space1) {
            TextField(text(key: .findInNote), text: $query)
              .focused($focused).onAppear { focused = true }
              .textInputAutocapitalization(.never)
              .submitLabel(.search).onSubmit { move(1) }
            if !query.isEmpty {
              Text(matches.isEmpty ? "0" : "\(index + 1)/\(matches.count)")
                .font(.caption.monospacedDigit()).fixedSize()
            }
            Group {
              Button { move(-1) } label: {
                commandLabel(.back, "chevron-up").frame(width: Tokens.rowIos, height: Tokens.rowIos)
              }
              Button { move(1) } label: {
                commandLabel(.forward, "chevron-down").frame(width: Tokens.rowIos, height: Tokens.rowIos)
              }.accessibilityIdentifier("nextMatch")
            }.disabled(matches.isEmpty)
            Button { presented = false } label: {
              commandLabel(.close, "close").frame(width: Tokens.rowIos, height: Tokens.rowIos)
            }
          }
          .labelStyle(.iconOnly).buttonStyle(.borderless)
          .padding(.horizontal, Tokens.space3).background(Color(rgba: colors.surfaceBar))
        }
      }
  }
}

extension EnvironmentValues {
  @Entry fileprivate var noteQuery: String?
  @Entry fileprivate var noteMatch: NoteMatch?
}

private struct FindText<Content: View>: View {
  let value: AttributedString
  let content: (AttributedString) -> Content
  @Environment(Vault.self) private var vault
  @Environment(\.noteQuery) private var query
  @Environment(\.noteMatch) private var selected
  @Environment(\.colors) private var colors
  @State private var id = UUID()

  init(_ value: AttributedString, @ViewBuilder content: @escaping (AttributedString) -> Content) {
    self.value = value
    self.content = content
  }

  var body: some View {
    let (highlighted, offsets) = highlights()
    content(highlighted)
      .backgroundPreferenceValue(Text.LayoutKey.self) { layouts in
        let lines = layouts.first?.layout.lineOffsets(in: String(value.characters)) ?? [:]
        Color.clear
          .preference(key: ReadingLines.self, value: lines)
          .background {
            if !offsets.isEmpty {
              GeometryReader { proxy in
                let top = proxy.frame(in: .named("reading")).minY
                Color.clear.preference(key: NoteMatches.self, value: offsets.map { offset in
                  let line = lines.keys.filter { $0 <= offset }.max() ?? 0
                  return NoteMatch(text: id, offset: offset, y: top + (lines[line] ?? 0))
                })
              }
            }
          }
      }
  }

  private func highlights() -> (AttributedString, [Int]) {
    guard let query else {
      return (vault.passage?.highlighted(value, color: colors.searchHighlight) ?? value, [])
    }
    guard !query.isEmpty else { return (value, []) }
    var result = value
    var offsets: [Int] = []
    let display = String(value.characters)
    var start = display.startIndex
    while let range = display.range(of: query, options: [.caseInsensitive, .diacriticInsensitive],
                                    range: start..<display.endIndex),
          !range.isEmpty, let part = Range(range, in: result) {
      let offset = range.lowerBound.utf16Offset(in: display)
      let active = selected?.text == id && selected?.offset == offset
      result[part].backgroundColor = Color(rgba: active ? colors.accent : colors.selection)
      result[part].foregroundColor = Color(rgba: active ? colors.textOnAccent : colors.text)
      offsets.append(offset)
      start = range.upperBound
    }
    return (result, offsets)
  }
}

extension Text.Layout {
  func lineOffsets(in display: String) -> [Int: CGFloat] {
    guard let first = flatMap({ $0 }).flatMap(\.characterIndices).min() else { return [:] }
    let text = display as NSString
    var start = 0
    var result: [Int: CGFloat] = [:]
    for (number, line) in enumerated() {
      let index = line.flatMap(\.characterIndices).min()
      if number > 0 && (line.isEmpty || index == first) {
        start = NSMaxRange(text.lineRange(for: NSRange(location: start, length: 0)))
      }
      if let index { result[start + first.distance(to: index)] = line.typographicBounds.rect.minY }
    }
    return result
  }
}
