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
      return grouped.keys.sorted().enumerated().map {
        BaseSection(id: $0, name: $1, rows: grouped[$1] ?? [])
      }
    }
    guard !groups.isEmpty else {
      let records = options.apply(rows)
      return [BaseSection(rows: records, stats: records.count == rows.count ? info.summaries : [])]
    }
    return groups.enumerated().map { index, group in
      let start = Int(group.offset)
      let visible = options.apply(Array(rows.dropFirst(start).prefix(Int(group.count))))
      return BaseSection(id: index, name: group.label, rows: visible,
        stats: visible.count == Int(group.count) ? group.summaries : [], board: UInt32(index))
    }
  }
}

struct BaseSection: Identifiable {
  var id = 0
  var name: String?
  let rows: [BaseRecord]
  var stats: [BaseSummary] = []
  var board: UInt32?
  var title: String { guard let name, !name.isEmpty else { return "None" }; return name }
}

struct BaseOptions {
  var query = ""
  var filter: Int?
  var value = ""
  var sort: Int?
  var descending = false
  var group: Int?
  var hidden: Set<Int> = []
  var collapsed: Set<Int> = []
  var active: Bool { filter != nil || sort != nil || group != nil || !hidden.isEmpty }

  func apply(_ records: [BaseRecord]) -> [BaseRecord] {
    var found = records.filter { row in
      if let filter, !row.cells[filter].text.localizedCaseInsensitiveContains(value), !value.isEmpty { return false }
      return query.isEmpty || row.path.localizedCaseInsensitiveContains(query)
        || row.cells.contains { $0.text.localizedCaseInsensitiveContains(query) }
    }
    if let sort {
      found.sort { lhs, rhs in
        let a = lhs.cells[sort], b = rhs.cells[sort]
        if let x = Double(a.raw), let y = Double(b.raw) { return descending ? x > y : x < y }
        return a.text.localizedStandardCompare(b.text) == (descending ? .orderedDescending : .orderedAscending)
      }
    }
    return found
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
