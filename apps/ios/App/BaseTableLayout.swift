import UIKit

// The title, column names and each group are separate sections. Only visible
// rows and columns need attributes, plus the two pinned edges.
final class BaseTableLayout: UICollectionViewLayout {
  struct Section {
    let y: CGFloat
    let heading: CGFloat
    let rows: Int
    var first: Int { heading > 0 ? 1 : 0 }
  }

  var sections: [Section] = []
  var columns = 0
  var firstWidth: CGFloat = 151
  var otherWidth: CGFloat = 132
  var rowHeight = Tokens.rowIos
  var bottom: CGFloat = 0
  private(set) var end: CGFloat = 0

  func append(heading: CGFloat, rows: Int = 0) {
    sections.append(Section(y: end, heading: heading, rows: rows))
    end += heading + CGFloat(rows) * rowHeight
  }

  func reset() {
    end = 0
    sections.removeAll(keepingCapacity: true)
  }

  override var collectionViewContentSize: CGSize {
    let width = firstWidth + otherWidth * CGFloat(columns - 1)
    return CGSize(width: max(collectionView?.bounds.width ?? 0, width), height: end + bottom)
  }

  override func shouldInvalidateLayout(forBoundsChange newBounds: CGRect) -> Bool { true }

  override func layoutAttributesForElements(in rect: CGRect) -> [UICollectionViewLayoutAttributes]? {
    var visible: [UICollectionViewLayoutAttributes] = []
    guard sections.count >= 2, let bounds = collectionView?.bounds else { return [] }
    let bodyLeft = max(rect.minX - firstWidth, bounds.minX)
    let bodyTop = max(rect.minY, bounds.minY + sections[1].heading)
    let left = max(0, Int(floor(bodyLeft / otherWidth)))
    let right = min(columns - 1, Int(ceil((rect.maxX - firstWidth) / otherWidth)))
    func add(_ section: Int, _ item: Int) {
      let path = IndexPath(item: item, section: section)
      if let attr = layoutAttributesForItem(at: path), attr.frame.intersects(rect) { visible.append(attr) }
    }
    func line(_ section: Int, _ first: Int) {
      add(section, first)
      if left < right {
        for column in left..<right { add(section, first + column + 1) }
      }
    }

    add(0, 0)
    if columns > 0 && sections[1].heading > 0 { line(1, 0) }
    for i in visibleSections(rect) {
      let section = sections[i]
      let origin = section.y + section.heading
      if section.heading > 0 && origin > bodyTop { add(i, 0) }
      let start = max(0, Int(floor((bodyTop - origin) / rowHeight)))
      let stop = min(section.rows, Int(ceil((rect.maxY - origin) / rowHeight)))
      if columns > 0 && start < stop {
        for row in start..<stop { line(i, section.first + row * columns) }
      }
    }
    return visible
  }

  private func visibleSections(_ rect: CGRect) -> Range<Int> {
    var start = 2
    var limit = sections.count
    while start < limit {
      let mid = (start + limit) / 2
      if sections[mid].y <= rect.minY { start = mid + 1 } else { limit = mid }
    }
    start = max(2, start - 1)
    var stop = start
    while stop < sections.count, sections[stop].y < rect.maxY { stop += 1 }
    return start..<stop
  }

  override func layoutAttributesForItem(at path: IndexPath) -> UICollectionViewLayoutAttributes? {
    guard let bounds = collectionView?.bounds, sections.indices.contains(path.section) else { return nil }
    let item = UICollectionViewLayoutAttributes(forCellWith: path)
    let section = sections[path.section]
    let heading = path.section == 1
    if !heading && path.item < section.first {
      item.frame = CGRect(x: bounds.minX, y: section.y, width: bounds.width, height: section.heading)
      return item
    }
    guard columns > 0 else { return nil }
    let index = path.item - (heading ? 0 : section.first)
    let column = index % columns
    let row = index / columns
    let x = column == 0 ? bounds.minX : firstWidth + otherWidth * CGFloat(column - 1)
    let y = heading ? max(section.y, bounds.minY) : section.y + section.heading + rowHeight * CGFloat(row)
    item.frame = CGRect(x: x, y: y, width: column == 0 ? firstWidth : otherWidth, height: heading ? section.heading : rowHeight)
    item.zIndex = (heading ? 2 : 0) + (column == 0 ? 1 : 0)
    return item
  }
}

final class BaseTableView: UICollectionView {
  var initial: CGPoint?
  var finding = false { didSet { if finding != oldValue { updateInset() } } }
  var editingOrigin: CGPoint?
  var editor: IndexPath? {
    didSet {
      guard editor != oldValue else { return }
      if editor == nil {
        initial = editingOrigin
        editingOrigin = nil
      } else if editingOrigin == nil {
        editingOrigin = initial ?? contentOffset
      }
      updateInset()
      setNeedsLayout()
    }
  }

  override func safeAreaInsetsDidChange() {
    super.safeAreaInsetsDidChange()
    updateInset()
  }

  private func updateInset() {
    let bottom = editor != nil || finding ? safeAreaInsets.bottom : 0
    if contentInset.bottom != bottom { contentInset.bottom = bottom }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard !bounds.isEmpty, contentSize.height > 0 else { return }
    var offset = initial ?? contentOffset
    initial = nil
    if let editor, let editingOrigin, !isDragging, !isDecelerating,
      let layout = collectionViewLayout as? BaseTableLayout,
      let cell = layout.layoutAttributesForItem(at: editor)?.frame {
      let bottom = cell.maxY + Tokens.fib13 - bounds.height + safeAreaInsets.bottom
      offset.y = min(cell.minY - layout.sections[1].heading, max(editingOrigin.y, bottom))
      offset.x = min(cell.minX - layout.firstWidth, max(editingOrigin.x, cell.maxX - bounds.width))
    } else if offset == contentOffset { return }
    offset.x = max(0, min(contentSize.width - bounds.width, offset.x))
    offset.y = max(0, min(contentSize.height + contentInset.bottom - bounds.height, offset.y))
    if offset != contentOffset { contentOffset = offset }
  }
}
