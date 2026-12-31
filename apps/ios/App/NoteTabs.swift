import SwiftUI

extension ScrollPosition {
  /// The top of a note. Without the type of its paragraphs, SwiftUI stops saying which one is being read.
  static let top = ScrollPosition(idType: Int.self, edge: .top)
}

enum ReadingPlace: Equatable, Codable {
  /// The first visible line. The anchor only fits the page it was measured on.
  struct Line: Equatable, Codable {
    let character: Int
    let top: CGFloat
    /// The height of its paragraph around the text.
    let padding: CGFloat?
  }

  case offset(CGFloat)
  case paragraph(Int, anchor: CGFloat, line: Line? = nil)

  var position: ScrollPosition {
    switch self {
    case .paragraph(let id, let anchor, _):
      ScrollPosition(id: id, anchor: UnitPoint(x: 0.5, y: anchor))
    case .offset(let y):
      ScrollPosition(idType: Int.self, y: y)
    }
  }
}

struct NoteTabs {
  enum Action: Equatable {
    case open(Entry), newTab(Entry), heading(Entry, String), result(Entry, Passage), back, forward
  }

  struct Bookmark {
    let entry: Entry
    let place: ReadingPlace
    let base: BasePlace
  }

  struct Tab: Identifiable {
    let id = UUID()
    var document: OpenDocument?
    var place = ReadingPlace.offset(0)
    var base = BasePlace()
    var past: [Bookmark] = []
    var future: [Bookmark] = []

    func destination(_ action: Action) -> Entry? {
      switch action {
      case .open(let entry): entry == document?.entry ? nil : entry
      case .newTab(let entry), .heading(let entry, _), .result(let entry, _): entry
      case .back: past.last?.entry
      case .forward: future.last?.entry
      }
    }

    private mutating func restore(_ bookmark: Bookmark) {
      place = bookmark.place
      base = bookmark.base
    }

    mutating func replace(with next: OpenDocument, for action: Action) {
      if let document {
        let current = Bookmark(entry: document.entry, place: place, base: base)
        switch action {
        case .back:
          future.append(current)
          restore(past.removeLast())
        case .forward:
          past.append(current)
          restore(future.removeLast())
        case .open, .newTab, .heading, .result:
          past.append(current)
          future.removeAll()
          place = .offset(0)
          base = BasePlace()
        }
      }
      if case .heading(_, let name) = action, let headings = next.headings,
        let index = headingAnchor(titles: headings.map(\.title), anchor: name) {
        place = .paragraph(headings[Int(index)].id, anchor: 0)
      }
      document = next
    }
  }

  private(set) var tabs = [Tab()]
  private(set) var selected = 0
  var current: Tab { tabs[selected] }

  func showingDownload(_ action: Action?) -> Self {
    guard let action, let entry = current.destination(action) else { return self }
    var display = self
    display.tabs[selected].document = OpenDocument(entry: entry, content: .downloading, headings: nil)
    return display
  }

  mutating func save(_ place: ReadingPlace) {
    tabs[selected].place = place
  }

  mutating func open(_ document: OpenDocument, for action: Action) {
    if case .newTab = action { add() }
    tabs[selected].replace(with: document, for: action)
  }

  struct Closed {
    let index: Int
    let selected: Bool
    let tabCount: Int
    let path: String
    let tab: Tab
  }

  func closing(_ change: FileChange.Result) -> [Closed] {
    tabs.enumerated().compactMap { index, tab in
      guard let path = tab.document?.entry.path, change.destination(path) == nil else { return nil }
      return Closed(index: index, selected: selected == index, tabCount: tabs.count, path: path, tab: tab)
    }
  }

  private mutating func reopen(_ closed: [Closed], from change: FileChange.Result) {
    var active = current.id
    for item in closed {
      guard let document = change.documents[item.path] else { continue }
      if item.tabCount == closed.count && tabs.count == 1 && current.document == nil {
        tabs.removeAll()
      }
      var tab = item.tab
      tab.document = document
      tabs.insert(tab, at: min(item.index, tabs.count))
      if item.selected { active = tab.id }
    }
    selected = tabs.firstIndex { $0.id == active } ?? 0
  }

  mutating func apply(_ change: FileChange.Result, restoring closed: [Closed] = []) {
    func updated(_ bookmark: Bookmark) -> Bookmark? {
      guard let path = change.destination(bookmark.entry.path), let entry = change.folder.files[path]
      else { return nil }
      return Bookmark(entry: entry, place: bookmark.place, base: bookmark.base)
    }
    for i in tabs.indices.reversed() {
      tabs[i].past = tabs[i].past.compactMap(updated)
      tabs[i].future = tabs[i].future.compactMap(updated)
      guard let old = tabs[i].document?.entry.path else { continue }
      guard let path = change.destination(old) else {
        close(i)
        continue
      }
      if let document = change.documents[path] { tabs[i].document = document }
      else if path != old { close(i) }
    }
    if !closed.isEmpty { reopen(closed, from: change) }
    if let path = change.open, let next = change.documents[path] {
      open(next, for: .open(next.entry))
    }
  }

  mutating func reload(_ document: OpenDocument) {
    for index in tabs.indices where tabs[index].document?.entry.path == document.entry.path {
      tabs[index].document = document
    }
  }

  mutating func add() {
    tabs.append(Tab())
    selected = tabs.count - 1
  }

  mutating func select(_ index: Int) {
    selected = index
  }

  mutating func close(_ index: Int) {
    tabs.remove(at: index)
    if tabs.isEmpty { tabs.append(Tab()) }
    if index < selected || selected >= tabs.count { selected -= 1 }
  }
}

extension NoteTabs {
  struct Session: Codable {
    let folder: String
    let barsHidden: Bool
    private let selected: Int
    private let items: [Item]
    var recent: [String]?

    var priority: [String] {
      var paths = recent ?? []
      if items.indices.contains(selected), let path = items[selected].path {
        paths.removeAll { $0 == path }
        paths.insert(path, at: 0)
      }
      return paths
    }

    private struct Item: Codable {
      let path: String?
      let place: ReadingPlace
      let view: String?
      let x: CGFloat
      let y: CGFloat
      let columns: [String: CGFloat]

      init(_ tab: Tab) {
        path = tab.document?.entry.path
        place = tab.place
        view = tab.base.name
        x = tab.base.horizontal
        y = tab.base.vertical
        columns = tab.base.columns
      }

      func load(in folder: OpenFolder) -> Tab? {
        var tab = Tab()
        if let path {
          let pending = !folder.listingFinished
          guard let entry = folder.files[path] ?? (pending ? fileTree(files: [path], folders: []).first { !$0.folder } : nil)
          else { return nil }
          if pending || folder.downloads?.listedAsMissing(path) == true {
            tab.document = OpenDocument(entry: entry, content: .downloading, headings: nil)
          } else {
            guard let document = try? OpenDocument(entry: entry, folder: folder) else { return nil }
            tab.document = document
          }
        }
        tab.place = place
        tab.base.select(view)
        tab.base.scrollX(x)
        tab.base.scrollY(y)
        for (column, offset) in columns { tab.base.scroll(column, to: offset) }
        return tab
      }
    }

    init(folder: OpenFolder, tabs: NoteTabs, barsHidden: Bool) {
      self.barsHidden = barsHidden
      self.folder = folder.root.standardizedFileURL.path
      selected = tabs.selected
      items = tabs.tabs.map(Item.init)
    }

    func restore(in folder: OpenFolder) -> NoteTabs {
      var result = NoteTabs()
      result.tabs.removeAll()
      for (index, item) in items.enumerated() {
        guard let tab = item.load(in: folder) else { continue }
        if index == selected { result.selected = result.tabs.count }
        result.tabs.append(tab)
      }
      return result.tabs.isEmpty ? NoteTabs() : result
    }
  }
}
