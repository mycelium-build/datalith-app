import Foundation

final class BasePages {
  let request: BaseRequest
  let info: BaseInfo
  let groups: [BaseGroup]
  private let pageSize: UInt32 = 64
  private var pages: [UInt32: [BaseRecord]] = [:]
  private var order: [UInt32] = []

  init(_ request: BaseRequest, info: BaseInfo) {
    self.request = request
    self.info = info
    var items = [BaseGroup]()
    for offset in stride(from: UInt32(0), to: info.groupCount, by: 128) {
      items += request.groups(offset: offset, count: 128)
    }
    groups = items
  }

  func row(_ index: UInt32) -> BaseRecord? {
    guard index < info.count else { return nil }
    let start = index - index % pageSize
    if pages[start] == nil {
      if order.count == 6 { pages[order.removeFirst()] = nil }
      order.append(start)
      pages[start] = request.rows(offset: start, count: pageSize)
    }
    let offset = Int(index - start)
    guard let page = pages[start], page.indices.contains(offset) else { return nil }
    return page[offset]
  }
}

extension BaseIssue {
  var explanation: String {
    guard line > 0 else { return message }
    return positionText(line: UInt64(line), column: column == 0 ? nil : UInt64(column))
      + "\n" + message
  }
}
