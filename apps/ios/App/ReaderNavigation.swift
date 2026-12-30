import SwiftUI

@MainActor @Observable
final class ReaderNavigation {
  private(set) var barsHidden = false
  private(set) var requested: NoteTabs.Action?
  @ObservationIgnored private(set) var navigationID = UUID()
  private(set) var tabs = NoteTabs()
  private(set) var showingTabs = false
  private(set) var failed = false
  private(set) var recent: [String] = []
  private(set) var passage: Passage?
  private var widePanel: Panel? = .files
  private var drawer: Panel? = .files
  private(set) var position = ScrollPosition(idType: Int.self)
  @ObservationIgnored private var place = ReadingPlace.offset(0)

  init(tabs: NoteTabs = NoteTabs(), barsHidden: Bool = false) {
    self.tabs = tabs
    place = tabs.current.place
    if tabs.current.document != nil {
      drawer = nil
      self.barsHidden = barsHidden
    }
  }

  func session(in folder: OpenFolder) -> NoteTabs.Session {
    var snapshot = tabs
    snapshot.save(place)
    return NoteTabs.Session(folder: folder, tabs: snapshot, barsHidden: barsHidden)
  }

  var document: OpenDocument? { tabs.current.document }

  func scroll(_ value: ScrollPosition) { position = value }
  func remember(_ value: ReadingPlace) { place = value }
  func fileMissing() { failed = true }
  func showTabs() { showingTabs = true }
  func closeDrawer() { drawer = nil }

  func hideBars(_ hidden: Bool) {
    if document?.entry.icon == "base" { tabs.current.base.hideBars(hidden) }
    if barsHidden != hidden { withAnimation(.easeInOut(duration: 0.22)) { barsHidden = hidden } }
  }

  func panel(_ layout: PanelLayout) -> Panel? {
    var visible = layout.split ? widePanel : drawer
    if !layout.independent && visible == .both { visible = .files }
    if document?.headings == nil { visible = visible?.removing(.outline) }
    return visible
  }

  func panelSelection(_ layout: PanelLayout) -> Binding<Panel?> {
    Binding(get: { self.panel(layout) }, set: { next in
      if layout.split { self.widePanel = next } else { self.drawer = next }
    })
  }

  var outlinePosition: Binding<ScrollPosition> {
    Binding(get: { self.position }, set: { self.scroll($0) })
  }

  var tabSheet: Binding<Bool> {
    Binding(get: { self.showingTabs }, set: { self.showingTabs = $0 })
  }

  var errorAlert: Binding<Bool> {
    Binding(get: { self.failed }, set: { self.failed = $0 })
  }

  var cursor: Int {
    guard let note = document?.source else { return 0 }
    if case .paragraph(let index, _) = place { return note.position(index) }
    if place == .offset(0) { return 0 }
    if let first = note.paragraphs.first { return Int(first.block.sourceStart) }
    return note.text.utf16.count
  }

  func closing(_ change: FileChange.Result) -> [NoteTabs.Closed] {
    tabs.save(place)
    return tabs.closing(change)
  }

  func apply(_ result: FileChange.Result, _ layout: PanelLayout, restoring closed: [NoteTabs.Closed]) {
    tabs.save(place)
    tabs.apply(result, restoring: closed)
    recent = recent.compactMap(result.destination)
    let previous = drawer
    restore(layout)
    if previous == .files && result.open == nil { drawer = previous }
    if result.open != nil && result.open != document?.entry.path { failed = true }
  }

  func beforeEditing() {
    passage = nil
    requested = nil
    tabs.save(place)
    barsHidden = false
  }

  func reloaded(_ documents: [OpenDocument], select path: String, cursor: Int, layout: PanelLayout) {
    for item in documents { tabs.reload(item) }
    if path != document?.entry.path, let item = documents.first(where: { $0.entry.path == path }) {
      tabs.open(item, for: .open(item.entry))
    }
    if let note = document?.source {
      let row = note.paragraphs.lastIndex { Int($0.block.sourceStart) <= cursor }
      if let row, row > 0 { tabs.save(.paragraph(row, anchor: 0.15)) }
      else { tabs.save(.offset(0)) }
    }
    restore(layout)
  }

  func update(_ document: OpenDocument) { tabs.reload(document) }

  func resolveLinks(in folder: OpenFolder) async {
    guard let text = document?.pendingText, let entry = document?.entry else { return }
    while folder.catalog.awaitingListing() {
      do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
    }
    guard folder.catalog.state() != .error else { return }
    let note = await Task.detached {
      NoteSource(text, path: entry.path, catalog: folder.catalog, editable: !folder.readOnly)
    }.value
    guard !Task.isCancelled, document?.entry == entry, document?.pendingText == text else { return }
    update(OpenDocument(entry: entry, content: .note(note), headings: note.headings))
  }

  func tabActions(_ layout: PanelLayout, folder: OpenFolder, openWindow: OpenWindowAction) -> TabActions {
    TabActions(select: { [self] index in
      if index != tabs.selected {
        tabs.save(place)
        tabs.select(index)
        restore(layout)
      }
      showingTabs = false
    }, close: { [self] index in
      let active = index == tabs.selected
      tabs.close(index)
      if active { restore(layout) }
    }, add: { [self] in
      tabs.save(place)
      tabs.add()
      restore(layout)
      showingTabs = false
    }, newWindow: { [self] path in
      do {
        let data = try folder.readOnly ? Data() : folder.root.bookmarkData(options: .minimalBookmark)
        openWindow(value: WindowNote(folder: data, path: path))
      } catch { failed = true }
    })
  }

  func navigate(_ action: NoteTabs.Action) {
    navigationID = UUID()
    requested = action
    drawer = nil
  }

  private func read(_ entry: Entry, in folder: OpenFolder) async throws -> OpenDocument {
    try await folder.downloads?.prioritize(entry.path)
    try Task.checkCancellation()
    return try await Task.detached { try OpenDocument(entry: entry, folder: folder) }.value
  }

  func loadRestored(_ entry: Entry, in folder: OpenFolder) async {
    do {
      let next = try await read(entry, in: folder)
      guard !Task.isCancelled, document?.entry == entry, document?.downloading == true else { return }
      update(next)
    } catch {
      if !Task.isCancelled && !(error is CancellationError) { failed = true }
    }
  }

  func load(_ action: NoteTabs.Action, _ layout: PanelLayout, folder: OpenFolder) async {
    guard let entry = tabs.current.destination(action) else {
      requested = nil
      return
    }
    do {
      let next = try await read(entry, in: folder)
      guard !Task.isCancelled else { return }
      let sameFile = document?.entry.path == next.entry.path
      tabs.save(place)
      tabs.open(next, for: action)
      restore(layout)
      if sameFile { position = tabs.current.place.position }
      if case .result(_, let hit) = action { passage = hit }
    } catch {
      guard !Task.isCancelled else { return }
      requested = nil
      if !(error is CancellationError) { failed = true }
    }
  }

  func restore(_ layout: PanelLayout) {
    navigationID = UUID()
    passage = nil
    if let path = document?.entry.path {
      recent.removeAll { $0 == path }
      recent.insert(path, at: 0)
      recent = Array(recent.prefix(20))
    }
    requested = nil
    barsHidden = layout.phone && tabs.current.base.barsHidden
    drawer = nil
    place = tabs.current.place
    position = ScrollPosition(idType: Int.self)
  }
}
