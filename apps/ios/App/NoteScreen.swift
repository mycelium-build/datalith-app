import SwiftUI

struct OpenDocument {
  enum Content {
    case downloading
    case note(NoteSource)
    case text(String)
    case image(UIImage?)
  }

  let id = UUID()
  let entry: Entry
  let content: Content
  let headings: [Heading]?
  var fileText: String? {
    switch content {
    case .note(let note): note.text
    case .text(let text): text
    case .image, .downloading: nil
    }
  }

  @MainActor func beginEditing(in folder: OpenFolder, cursor: Int, canStart: @MainActor () -> Bool = { true }) async -> NoteDraft? {
    guard source != nil, let latest = try? await folder.provider.latestText(entry.path),
      !Task.isCancelled, canStart() else { return nil }
    return NoteDraft(entry: entry, source: latest, cursor: cursor, folder: folder)
  }

  var downloading: Bool {
    if case .downloading = content { return true }
    return false
  }

  var pendingText: String? {
    guard case .note(let note) = content, note.waitingForIndex else { return nil }
    return note.text
  }

  var source: NoteSource? {
    guard case .note(let note) = content, note.editable else { return nil }
    return note
  }
}

extension OpenDocument {
  init(entry: Entry, folder: OpenFolder) throws {
    self.entry = entry
    switch entry.icon {
    case "image":
      content = .image(UIImage(data: try folder.provider.read(path: entry.path)))
      headings = nil
    case "note":
      let text = try folder.vault.readText(path: entry.path)
      let note = NoteSource(text, path: entry.path, catalog: folder.catalog, editable: !folder.readOnly)
      content = .note(note)
      headings = note.headings
    default:
      content = .text(try folder.vault.readText(path: entry.path))
      headings = nil
    }
  }
}

// Its closures read the current vault when they run. Only what it shows decides whether it redraws,
// so files that arrive in the vault leave the open note alone.
struct NoteScreen: View, @MainActor Equatable {
  static func == (old: Self, new: Self) -> Bool {
    old.document.id == new.document.id && old.layout == new.layout
  }

  let document: OpenDocument
  let layout: PanelLayout
  let initial: ReadingPlace
  let navigation: ReaderNavigation
  let edit: (Int) -> Void
  let hideBars: (Bool) -> Void
  @Environment(\.fileCommands) private var commands
  @State private var onTop = true
  @Namespace private var viewport
  @Environment(\.passage) private var passage
  @State private var finding = false
  @State private var query = ""
  @State private var matches = ReadingMatches()
  @State private var highlighted: Int?
  @State private var line = ReadingLine()
  // The view each footnote was called from.
  @State private var calls: [UInt32: ReadingPlace] = [:]

  var body: some View {
    let top = layout.insets.top + (layout.phone ? 0 : Tokens.fib13) + layout.tabRowHeight
    let margin = finding ? top + Tokens.rowIos + Tokens.fib13 : top
    // Leave room to bring even the last heading to the top.
    let bottom = document.headings?.isEmpty == false
      ? layout.size.height - Tokens.rowIos : layout.insets.bottom
    ScrollView {
      VStack(alignment: .leading, spacing: 0) {
        FileTitle(entry: document.entry)
          .environment(\.readingMarks, matches.marks(ReadingMatches.title))
          .passageHighlight(highlighted == ReadingMatches.title)
          .padding(.horizontal, Tokens.marginIos)
        LazyVStack(alignment: .leading, spacing: Tokens.fib13) {
          // The page aligns with its paragraphs: a margin outside them would be scrolled away.
          blocks(top: margin).padding(.horizontal, Tokens.marginIos)
        }
        .scrollTargetLayout()
      }
      .foregroundStyle(Colors.text)
      .frame(maxWidth: Tokens.measure + 2 * Tokens.marginIos, alignment: .leading)
      .padding(.bottom, Tokens.fib13 + bottom)
    }
    .coordinateSpace(name: viewport)
    .modifier(NotePosition(navigation: navigation, line: line))
    .task {
      if initial != .offset(0) {
        await Task.yield()
        guard !Task.isCancelled else { return }
        line.resume(initial)
        navigation.opened(line)
        navigation.scroll(initial.position)
      } else {
        navigation.opened(line)
      }
    }
    .onDisappear { navigation.closed(line) }
    .modifier(scroll(top))
    .overlay(alignment: .top) {
      if finding {
        FindInView(query: $query, count: matches.count, move: move) {
          matches = ReadingMatches()
          var transaction = Transaction()
          transaction.scrollContentOffsetAdjustmentBehavior = .disabled
          withTransaction(transaction) {
            finding = false
            if onTop { navigation.scroll(ScrollPosition(edge: .top)) }
          }
        }
        .padding(.horizontal, Tokens.fib13)
        .frame(maxWidth: Tokens.measure)
        .padding(.top, top)
      }
    }
    .task(id: passage) { await reveal() }
    .onChange(of: document.id) { calls = [:] }
    .onChange(of: query) { _, value in
      guard finding else { return }
      matches = ReadingMatches(value, document: document)
      move(0)
    }
    .onScrollGeometryChange(for: CGFloat.self) { geometry in
      geometry.contentOffset.y + geometry.contentInsets.top
    } action: { _, offset in
      moved(offset)
    }
    .onScrollGeometryChange(for: CGFloat.self) { $0.containerSize.width } action: { _, width in
      line.resized(width)
      keepLine()
    }
    .contentMargins(.top, margin, for: .scrollContent)
    .contentMargins(.top, layout.insets.top, for: .scrollIndicators)
    .contentMargins(.bottom, layout.insets.bottom, for: .scrollIndicators)
  }

  private func moved(_ offset: CGFloat) {
    if offset < -1 && navigation.isRead(on: line) && !navigation.position.isPositionedByUser {
      navigation.scroll(ScrollPosition(edge: .top))
    }
    let offset = max(0, offset)
    if onTop != (offset == 0) { onTop = offset == 0 }
    guard navigation.isRead(on: line) else { return }
    if offset == 0 || navigation.position.viewID(type: Int.self) == nil { navigation.remember(.offset(offset)) }
  }

  private func track(_ row: ReadingLine.Row?) {
    guard !onTop, navigation.isRead(on: line) else { return }
    // Lazy stacks estimate earlier rows. Restore the visible paragraph at its own anchor.
    if let row { line.moved(row) }
    if let row, row.first, let visible = line.visible(in: row.paragraph) {
      navigation.remember(.paragraph(row.paragraph, anchor: row.travel > 0 ? row.top / row.travel : 0, line: visible))
    }
    keepLine()
  }

  private func keepLine() {
    guard !onTop, navigation.isRead(on: line), let place = line.correction() else { return }
    navigation.scroll(place)
    Task { if navigation.isRead(on: line), let place = line.missed() { navigation.scroll(place) } }
  }

  private func scroll(_ top: CGFloat) -> DocumentScroll {
    let canFind = !finding && document.headings != nil
    return DocumentScroll(phone: layout.phone, searchTop: canFind ? top : nil, hideBars: hideBars, onDrag: line.release) {
      finding = true
    }
  }

  private func reveal() async {
    guard let passage else { return }
    finding = false
    query = ""
    await Task.yield()
    guard !Task.isCancelled else { return }
    matches = ReadingMatches()
    highlighted = ReadingMatches(passage, document: document).selected?.paragraph
    if let highlighted { show(highlighted) }
    do { try await Task.sleep(for: .milliseconds(563)) } catch { return }
    self.highlighted = nil
  }

  private func move(_ step: Int) {
    matches.move(step)
    if let selected = matches.selected { show(selected.paragraph) }
  }

  private func show(_ paragraph: Int) {
    if paragraph < 0 {
      if !onTop { navigation.scroll(ScrollPosition(edge: .top)) }
    } else {
      navigation.scroll(ReadingPlace.paragraph(paragraph, anchor: 0.35).position)
    }
  }

  private func follow(_ note: Footnote) {
    guard case .note(let reading) = document.content, let rows = reading.footnotes[note.number] else { return }
    if !note.definition {
      calls[note.number] = onTop ? .offset(0) : navigation.place
      if let row = rows.definition { show(row) }
    } else if let place = calls[note.number] {
      navigation.scroll(place == .offset(0) ? ScrollPosition(edge: .top) : place.position)
    } else if let row = rows.call { show(row) }
  }

  private func editProperty(_ reading: NoteSource) {
    if reading.editable { edit(reading.propertyOffset) }
    else { commands?.perform(.readOnly) }
  }

  @ViewBuilder private func blocks(top: CGFloat) -> some View {
    switch document.content {
    case .downloading:
      ProgressView("Loading from iCloud…")
    case .note(let reading):
      if let error = reading.propertyError {
        Button {
          editProperty(reading)
        } label: { Text(error).multilineTextAlignment(.leading).foregroundStyle(Colors.danger) }
      }
      if !reading.properties.isEmpty {
        PropertyCard(properties: reading.properties)
          .environment(\.readingMarks, matches.marks(ReadingMatches.properties))
          .passageHighlight(highlighted == ReadingMatches.properties)
          .padding(.horizontal, -Tokens.fib8)
          .padding(.bottom, Tokens.fib8)
      }
      ForEach(reading.paragraphs.indices, id: \.self) { index in
        ReadingBlock(document: document.id, index: index, paragraph: reading.paragraphs[index], ruled: index == reading.firstFootnote, edit: { run, offset in
          if reading.editable { edit(reading.position(index, run: run, offset: offset)) }
          else { commands?.perform(.readOnly) }
        }, toggle: { offset in
          commands?.perform(reading.editable ? .toggle(document.entry, reading.text, offset) : .readOnly)
        }, follow: follow)
          .equatable()
          .environment(\.readingMarks, matches.marks(index))
          .passageHighlight(highlighted == index)
          .frame(maxWidth: .infinity, alignment: .leading)
          .id(index)
          .modifier(LineTracking(line: line, paragraph: reading.paragraphs[index], index: index, viewport: viewport, top: top,
            height: layout.fullHeight - top) { row in track(row) })
      }
    case .text(let source):
      Text(source).textStyle(.body)
    case .image(nil):
      MissingImage(target: document.entry.path)
    case .image(let image?):
      ZoomableImage(bitmap: image, label: document.entry.title)
        .frame(maxWidth: .infinity, minHeight: max(0, layout.fullHeight - 2 * (top + Tokens.barIos)))
    }
  }
}
