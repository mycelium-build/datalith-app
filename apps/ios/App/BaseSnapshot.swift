import SwiftUI

struct BaseSnapshot {
  let request: BaseRequest
  let info: BaseInfo
  let views: [BaseViewName]
  let view: BaseViewName
  let rows: [BaseRecord]
  let groups: [BaseGroup]
  let cards: BaseCardLayout?
  let graph: MobileGraph?

  init?(_ request: BaseRequest) {
    guard let info = request.info() else { return nil }
    let views = request.views()
    guard views.indices.contains(Int(info.selected)) else { return nil }
    self.request = request
    self.info = info
    self.views = views
    view = views[Int(info.selected)]
    graph = request.graph()
    cards = request.cardLayout()
    rows = graph == nil ? Self.pages(info.count, request.rows) : []
    groups = Self.pages(info.groupCount, request.groups)
  }

  private static func pages<T>(_ count: UInt32, _ load: (UInt32, UInt32) -> [T]) -> [T] {
    stride(from: UInt32(0), to: count, by: 128).flatMap { load($0, 128) }
  }

  var first: Int { info.columns.firstIndex { $0.source == "file.name" } ?? 0 }

  func sections(_ options: BaseOptions) -> [BaseSection] {
    if let key = options.group {
      let records = options.apply(rows)
      if key < 0 { return [BaseSection(rows: records)] }
      let grouped = Dictionary(grouping: records) { $0.cells[key].text }
      return grouped.keys.sorted().map {
        BaseSection(name: $0, rows: grouped[$0] ?? [])
      }
    }
    guard !groups.isEmpty else {
      let records = options.apply(rows)
      return [BaseSection(rows: records, stats: records.count == rows.count ? info.summaries : [])]
    }
    return groups.enumerated().map { index, group in
      let start = Int(group.offset)
      let visible = options.apply(Array(rows.dropFirst(start).prefix(Int(group.count))))
      return BaseSection(name: group.label, rows: visible,
        stats: visible.count == Int(group.count) ? group.summaries : [], board: UInt32(index))
    }
  }
}

struct BaseSection: Identifiable {
  var id: String { name ?? "" }
  var name: String?
  let rows: [BaseRecord]
  var stats: [BaseSummary] = []
  var board: UInt32?
  var title: String { guard let name, !name.isEmpty else { return "None" }; return name }
}

struct BaseOptions {
  var query = ""
  var filters: [Int: String] = [:]
  var sort: Int?
  var descending = false
  var group: Int?
  var hidden: Set<Int> = []
  var collapsed: Set<String> = []
  var active: Bool { !filters.isEmpty || sort != nil || group != nil || !hidden.isEmpty }

  func apply(_ records: [BaseRecord]) -> [BaseRecord] {
    let filtered = filters.isEmpty ? records : records.filter { row in
      filters.allSatisfy { column, value in row.cells[column].text == value }
    }
    guard !query.isEmpty || sort != nil else { return filtered }
    return visibleBaseRows(rows: filtered, query: query, filter: nil, value: "",
      sort: sort.map(UInt32.init), descending: descending)
  }
}

extension BaseKind {
  var icon: Icon {
    switch self {
    case .table: .table
    case .list: .list
    case .cards: .layoutGrid
    case .kanban: .kanban
    case .graph: .graph
    }
  }
}

// Each history entry owns its view. Record motion without redrawing the tab bar on every frame.
@Observable final class BasePlace {
  private(set) var name: String?
  private(set) var options = BaseOptions()
  @ObservationIgnored private(set) var horizontal: CGFloat = 0
  @ObservationIgnored private(set) var vertical: CGFloat = 0
  @ObservationIgnored private(set) var columns: [String: CGFloat] = [:]
  @ObservationIgnored private var fields: [String] = []
  @ObservationIgnored private(set) var barsHidden = false

  var settings: Binding<BaseOptions> {
    Binding(get: { self.options }, set: { self.options = $0 })
  }

  func load(columns: [String]) {
    guard fields != columns else { return }
    defer { fields = columns }
    guard !fields.isEmpty else { return }
    // A changed definition can move or drop columns while the view stays open.
    func index(_ old: Int) -> Int? {
      guard fields.indices.contains(old) else { return nil }
      return columns.firstIndex(of: fields[old])
    }
    var filters: [Int: String] = [:]
    for (old, value) in options.filters {
      if let key = index(old) { filters[key] = value }
    }
    options.filters = filters
    options.hidden = Set(options.hidden.compactMap(index))
    options.sort = options.sort.flatMap(index)
    if let group = options.group, group >= 0 { options.group = index(group) }
  }

  func hideBars(_ hide: Bool) { barsHidden = hide }
  func scrollX(_ x: CGFloat) { horizontal = x }
  func scrollY(_ y: CGFloat) { vertical = y }
  func scroll(_ column: String, to y: CGFloat) { columns[column] = y }

  func select(_ name: String?) {
    self.name = name
    options = BaseOptions()
    horizontal = 0
    vertical = 0
    columns = [:]
  }
}

struct BaseScroll: ViewModifier {
  let view: String?
  let horizontal: Bool
  let offset: CGFloat
  let remember: (CGFloat) -> Void
  var focus: CGFloat?
  var editingOffset: CGFloat?
  @State private var position = ScrollPosition()
  @State private var visibleHeight: CGFloat = 0

  func body(content: Content) -> some View {
    content
      .scrollPosition($position)
      .transaction { if focus != nil { $0.scrollContentOffsetAdjustmentBehavior = .disabled } }
      .onChange(of: focus) { reveal() }
      // The last rows can only move up once the keyboard has shortened the viewport.
      .onScrollGeometryChange(for: CGFloat.self) { $0.containerSize.height } action: { _, height in
        visibleHeight = height
        reveal()
      }
      .onChange(of: view, initial: true) {
        guard view != nil else { return }
        if horizontal { position.scrollTo(x: offset) }
        else { position.scrollTo(y: offset) }
      }
      .onScrollGeometryChange(for: CGFloat.self) { scroll in
        horizontal ? scroll.contentOffset.x : scroll.contentOffset.y + scroll.contentInsets.top
      } action: { _, value in
        if view != nil { remember(max(0, value)) }
        if focus != nil { reveal(current: value) }
      }
  }

  private func reveal(current: CGFloat? = nil) {
    guard let focus, visibleHeight > 0 else { return }
    let top = focus - 2 * Tokens.rowIos
    let bottom = focus + Tokens.rowIos - visibleHeight
    let y = min(top, max(editingOffset ?? offset, bottom))
    if abs(max(0, y) - (current ?? offset)) > 0.5 { position.scrollTo(y: max(0, y)) }
  }
}
