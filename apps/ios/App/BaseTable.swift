import SwiftUI
import UIKit

struct BaseTable<Title: View>: UIViewRepresentable {
  let rows: BaseRows
  let title: Title
  let finding: Bool
  let phone: Bool
  let hideBars: (Bool) -> Void
  @Binding var pull: CGFloat
  let find: () -> Void

  func makeCoordinator() -> Source { Source(self) }

  func makeUIView(context: Context) -> BaseTableView {
    let source = context.coordinator
    let view = BaseTableView(frame: .zero, collectionViewLayout: source.layout)
    view.initial = CGPoint(x: rows.place.horizontal, y: rows.place.vertical)
    view.contentInsetAdjustmentBehavior = .never
    view.alwaysBounceVertical = true
    view.keyboardDismissMode = .interactive
    view.allowsSelection = false
    view.selfSizingInvalidation = .disabled
    view.register(BaseTableCell.self, forCellWithReuseIdentifier: "value")
    view.register(UICollectionViewCell.self, forCellWithReuseIdentifier: "heading")
    view.register(UICollectionViewCell.self, forCellWithReuseIdentifier: "editor")
    view.dataSource = source
    view.delegate = source
    return view
  }

  func updateUIView(_ view: BaseTableView, context: Context) {
    context.coordinator.update(view, table: self, environment: context.environment)
  }

  private struct Appearance: Equatable {
    let size: DynamicTypeSize
    let titleWidth: CGFloat
    let light = Preferences.shared.light
    let dark = Preferences.shared.dark
    let font = Preferences.shared.font(.interface)
  }

  final class Source: NSObject, UICollectionViewDataSource, UICollectionViewDelegate {
    let layout = BaseTableLayout()
    private var table: BaseTable
    private var rows: BaseRows { table.rows }
    private var options = BaseOptions()
    private var groups: [BaseSection] = []
    private var columns: [Int] = []
    private var grid: [GridItem] = []
    private var appearance: Appearance?
    private var cellStyle = BaseTableCell.Style(.large)
    private var title: UIContentConfiguration?
    private var drag = DocumentDrag()
    private var editor: IndexPath?
    private var savedCell: BaseCellEdit?

    init(_ table: BaseTable) { self.table = table }

    private func keepSavedCell(until next: BaseRows) {
      // Only a successful write closes the editor while saving. The next
      // snapshot supplies the formatted value and any new row position.
      if rows.data.request !== next.data.request {
        savedCell = nil
      } else if let edit = rows.edit, edit !== next.edit, edit.saving {
        savedCell = edit
      }
    }

    func update(_ view: BaseTableView, table next: BaseTable, environment: EnvironmentValues) {
      let style = Appearance(size: environment.dynamicTypeSize, titleWidth: environment.fileTitleWidth)
      let settings = next.rows.place.options
      let resized = rows.width != next.rows.width
      let refresh = appearance != style ||
        rows.data.request !== next.rows.data.request || table.finding != next.finding
      let changed = settings != options
      let edited = rows.edit !== next.rows.edit
      keepSavedCell(until: next.rows)
      let previous = editor
      let oldCount = layout.sections.count
      table = next
      view.finding = table.finding
      if layout.bottom != rows.bottomInset {
        layout.bottom = rows.bottomInset
        layout.invalidateLayout()
      }
      if refresh || changed {
        let keepSearch = !refresh && table.finding && settings.query != options.query
        options = settings
        if appearance != style { cellStyle = BaseTableCell.Style(style.size) }
        appearance = style
        if !keepSearch {
          title = UIHostingConfiguration {
            next.title.dynamicTypeSize(style.size)
              .environment(\.fileTitleWidth, style.titleWidth)
              .environment(\.fileCommands, environment.fileCommands)
              .foregroundStyle(Colors.text).padding(.bottom, Tokens.fib13)
          }.margins(.all, 0)
        }
        view.backgroundColor = cellStyle.background
        rebuild(style.size)
        editor = editingPath()
        view.editor = editor
        if keepSearch {
          // Leave the active search field mounted as its results change.
          UIView.performWithoutAnimation {
            view.performBatchUpdates {
              view.deleteSections(IndexSet(integersIn: 1..<oldCount))
              view.insertSections(IndexSet(integersIn: 1..<layout.sections.count))
            }
          }
        } else {
          view.reloadData()
        }
      } else {
        // The cells don't depend on the width, which changes on every frame while a panel moves.
        if resized { arrange(style.size) }
        guard edited else { return }
        editor = editingPath()
        view.editor = editor
        let paths = Set([previous, editor].compactMap { $0 })
        UIView.performWithoutAnimation { view.reloadItems(at: Array(paths)) }
      }
    }

    private func editingPath() -> IndexPath? {
      guard let key = rows.edit?.key, let column = columns.firstIndex(of: key.column) else { return nil }
      for (index, group) in groups.enumerated() where !options.collapsed.contains(group.id) {
        if let row = group.rows.firstIndex(where: { $0.path == key.row.path }) {
          let section = index + 2
          return IndexPath(item: layout.sections[section].first + row * columns.count + column, section: section)
        }
      }
      return nil
    }

    private func rebuild(_ size: DynamicTypeSize) {
      groups = rows.data.sections(options)
      if groups.allSatisfy({ $0.rows.isEmpty }) { groups = [] }
      columns = rows.columns
      arrange(size)
    }

    private func arrange(_ size: DynamicTypeSize) {
      grid = rows.summaryGrid(groups, size: size)
      layout.reset()
      layout.columns = columns.count
      let scale = max(1, TypeStyle.ui.points(at: size) / TypeStyle.ui.size)
      layout.firstWidth = min(ceil(151 * scale), max(1, floor(rows.width * 0.48)))
      layout.otherWidth = min(ceil(132 * scale), max(1, rows.width - layout.firstWidth))
      layout.rowHeight = ceil(rowHeight * scale)
      layout.append(heading: measure(title))
      layout.append(heading: groups.isEmpty ? 0 : ceil(46 * scale))
      let name = TypeStyle.uiStrong.uiFont(at: size)
      let count = TypeStyle.caption.uiFont(at: size)
      for group in groups {
        let height = headingHeight(group, name: name, count: count)
        layout.append(heading: height, rows: options.collapsed.contains(group.id) ? 0 : group.rows.count)
      }
      if groups.isEmpty || rows.data.info.omitted > 0 { layout.append(heading: measure(footer)) }
      layout.invalidateLayout()
    }

    private var rowHeight: CGFloat {
      switch rows.data.info.rowHeight {
      case "tall": 76
      case "extra tall": 96
      case "medium": 56
      default: Tokens.rowIos
      }
    }

    // Grouping by name can produce one heading per file. Only measure SwiftUI
    // content when the name wraps or the group has a summary grid.
    private func headingHeight(_ group: BaseSection, name: UIFont, count: UIFont) -> CGFloat {
      if !group.stats.isEmpty && !options.collapsed.contains(group.id) { return measure(heading(group)) }
      guard group.name != nil else { return 0 }
      let label = (group.title as NSString).size(withAttributes: [.font: name])
      let digits = (group.rows.count.formatted() as NSString).size(withAttributes: [.font: count])
      let insets = 2 * Tokens.marginIos + Tokens.iconSm + 4 * Tokens.fib8
      if ceil(label.width) + ceil(digits.width) + insets > rows.width || group.title.contains("\n") {
        return measure(heading(group))
      }
      return 2 * Tokens.fib13 + max(Tokens.iconSm, (name.pointSize * TypeStyle.uiStrong.leading).rounded())
    }

    private func measure(_ configuration: UIContentConfiguration?) -> CGFloat {
      guard let configuration else { return 0 }
      let size = configuration.makeContentView().systemLayoutSizeFitting(
        CGSize(width: rows.width, height: UIView.layoutFittingCompressedSize.height),
        withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel)
      return ceil(size.height)
    }

    private func heading(_ group: BaseSection) -> UIContentConfiguration {
      UIHostingConfiguration {
        rows.group(group, grid).dynamicTypeSize(appearance?.size ?? .large)
          .frame(maxWidth: .infinity, alignment: .leading)
          .foregroundStyle(Colors.text).background(Colors.surfaceControl)
      }.margins(.all, 0)
    }

    private var footer: UIContentConfiguration {
      UIHostingConfiguration {
        VStack(alignment: .leading, spacing: Tokens.fib13) {
          if groups.isEmpty { Text("No Notes Found").textStyle(.ui).foregroundStyle(Colors.textMuted) }
          if rows.data.info.omitted > 0 {
            Text("\(rows.data.info.omitted) rows omitted").textStyle(.caption).foregroundStyle(Colors.text)
          }
        }.dynamicTypeSize(appearance?.size ?? .large)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.horizontal, Tokens.marginIos).padding(.vertical, Tokens.fib13)
      }.margins(.all, 0)
    }

    func numberOfSections(in view: UICollectionView) -> Int { layout.sections.count }

    func collectionView(_ view: UICollectionView, numberOfItemsInSection section: Int) -> Int {
      if section == 1 { return groups.isEmpty ? 0 : columns.count }
      let part = layout.sections[section]
      return part.first + part.rows * columns.count
    }

    func collectionView(_ view: UICollectionView, cellForItemAt path: IndexPath) -> UICollectionViewCell {
      let section = layout.sections[path.section]
      if path.section != 1 && path.item < section.first {
        let cell = view.dequeueReusableCell(withReuseIdentifier: "heading", for: path)
        if path.section == 0 { cell.contentConfiguration = title }
        else if path.section - 2 == groups.count { cell.contentConfiguration = footer }
        else { cell.contentConfiguration = heading(groups[path.section - 2]) }
        return cell
      }
      if path == editor, let edit = rows.edit {
        let cell = view.dequeueReusableCell(withReuseIdentifier: "editor", for: path)
        cell.contentConfiguration = UIHostingConfiguration {
          BaseCellField(edit: edit, vault: rows.vault, submit: rows.endEditing)
            .id(ObjectIdentifier(edit)).foregroundStyle(Colors.text)
        }.margins(.vertical, 0).margins(.horizontal, Tokens.fib8)
        return cell
      }
      let cell = view.dequeueReusableCell(withReuseIdentifier: "value", for: path) as! BaseTableCell
      let header = path.section == 1
      let item = path.item - (header ? 0 : section.first)
      let column = columns[item % columns.count]
      let name = rows.data.info.columns[column].label
      let first = column == columns.first
      if header {
        cell.show(name, column: nil, first: first, style: cellStyle)
        cell.activate = nil
      } else {
        let row = groups[path.section - 2].rows[item / columns.count]
        let value = if let savedCell, savedCell.key == BaseSelection(row: row, column: column) {
          savedCell.text
        } else {
          row.cells[column].text
        }
        cell.show(value, column: name, first: first, style: cellStyle)
        cell.activate = { [weak self] in self?.activate(row, column: column) }
      }
      return cell
    }

    private func activate(_ row: BaseRecord, column: Int) {
      let cell = row.cells[column]
      if column == rows.data.first { rows.open(row.path) }
      else if rows.writable && cell.editable { rows.select(BaseSelection(row: row, column: column)) }
      else { rows.open(cell.links.first?.destination.path ?? row.path) }
    }

    func scrollViewWillBeginDragging(_ view: UIScrollView) {
      let velocity = view.panGestureRecognizer.velocity(in: nil)
      drag = DocumentDrag(beganAtTop: view.contentOffset.y <= 1 && abs(velocity.y) > abs(velocity.x),
        canScroll: view.contentSize.height > view.bounds.height)
      if rows.edit != nil {
        (view as? BaseTableView)?.editingOrigin = nil
        rows.endEditing()
      }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
      guard let view = scrollView as? BaseTableView, view.initial == nil else { return }
      if view.editingOrigin == nil {
        rows.place.scrollX(max(0, view.contentOffset.x))
        rows.place.scrollY(max(0, view.contentOffset.y))
      }
      guard view.isDragging else { return }
      let y = view.panGestureRecognizer.translation(in: nil).y
      if drag.beganAtTop && !table.finding { table.pull = max(0, y) }
      if table.phone { drag.update(y, hideBars: table.hideBars) }
    }

    func scrollViewDidEndDragging(_ view: UIScrollView, willDecelerate: Bool) {
      if table.pull > 0 { table.find() }
    }
  }
}
