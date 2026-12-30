import SwiftUI

struct BaseViewMenu: View {
  let views: [BaseViewName]
  let current: BaseViewName
  let select: (String) -> Void

  var body: some View {
    Menu {
      ForEach(views, id: \.name) { view in
        Button {
          if view.name != current.name { select(view.name) }
        } label: {
          Label { Text(view.name) } icon: {
            if view.name == current.name { Icon.check.image() }
            else { view.kind.icon.image() }
          }
        }
      }
    } label: {
      HStack(spacing: Tokens.fib8) {
        PixelIcon(current.kind.icon, size: Tokens.iconSm)
        Text(current.name).textStyle(.ui)
        PixelIcon(.chevronDown, size: Tokens.iconSm)
      }
      .frame(minHeight: Tokens.rowIos)
      .foregroundStyle(Colors.textMuted)
    }
  }
}

struct BaseMenu: View {
  let data: BaseSnapshot
  @Binding var options: BaseOptions
  let find: () -> Void
  let yaml: () -> Void
  let writable: Bool

  var body: some View {
    FilterLabel(title: "View Options", active: options.active)
      .frame(width: Tokens.rowIos, height: Tokens.rowIos)
      .accessibilityHidden(true)
      .overlay { OptionsButton(menu: menu) }
      .onChange(of: options.filters) { Feedback.select() }
  }

  var menu: UIMenu {
    var items: [UIMenuElement] = []
    if data.graph != nil {
      items.append(UIAction(title: "Find a Note") { _ in find() })
    } else {
      items.append(filters)
      items.append(sort)
      if data.view.kind != .kanban { items.append(groups) }
      items.append(columns)
      if options.active { items.append(action("Reset") { options = BaseOptions() }) }
    }
    if writable {
      let edit = UIAction(title: "Edit the YAML File") { _ in yaml() }
      items.append(UIMenu(options: .displayInline, children: [edit]))
    }
    return UIMenu(identifier: .init("viewOptions"), children: items)
  }

  private func action(_ title: String, selected: Bool = false, perform: @escaping () -> Void) -> UIAction {
    UIAction(title: title, attributes: .keepsMenuPresented, state: selected ? .on : .off) { _ in perform() }
  }

  private var filters: UIMenu {
    let columns = data.info.columns.enumerated().map { index, column in
      // A column can have a different value in every row. Only build the list the user opens.
      let choices = UIDeferredMenuElement.uncached { complete in
        let values = Set(data.rows.map { $0.cells[index].text }).sorted()
        let current = options.filters[index]
        let all = action("All", selected: current == nil) { options.filters[index] = nil }
        complete([all] + values.map { value in
          action(value.isEmpty ? "Empty" : value, selected: current == value) { options.filters[index] = value }
        })
      }
      return UIMenu(title: column.label, identifier: .init("filter.\(index)"), options: .singleSelection, children: [choices])
    }
    return UIMenu(title: "Filter", identifier: .init("filter"), children: columns)
  }

  private var sort: UIMenu {
    let original = action("From File") { options.sort = nil; options.descending = false }
    let choices = data.info.columns.enumerated().map { index, column in
      let selected = options.sort == index
      let direction = options.descending ? "Descending" : "Ascending"
      let item = action(selected ? "\(column.label) · \(direction)" : column.label) {
        Feedback.select()
        options.descending = options.sort == index && !options.descending
        options.sort = index
      }
      if selected { item.image = UIImage(systemName: options.descending ? "arrow.up" : "arrow.down") }
      return item
    }
    return UIMenu(title: "Sort By", identifier: .init("sort"), children: [original] + choices)
  }

  private var groups: UIMenu {
    let original = action("From File", selected: options.group == nil) { options.group = nil }
    let none = action("None", selected: options.group == -1) { options.group = -1 }
    let choices = data.info.columns.enumerated().map { index, column in
      action(column.label, selected: options.group == index) { options.group = index }
    }
    return UIMenu(title: "Group By", identifier: .init("group"), options: .singleSelection, children: [original, none] + choices)
  }

  private var columns: UIMenu {
    let choices = data.info.columns.enumerated().map { index, column in
      let visible = !options.hidden.contains(index)
      let item = action(column.label, selected: visible) {
        if visible { options.hidden.insert(index) } else { options.hidden.remove(index) }
      }
      if index == data.first { item.attributes.insert(.disabled) }
      return item
    }
    return UIMenu(title: "Columns", identifier: .init("columns"), children: choices)
  }
}

private struct OptionsButton: UIViewRepresentable {
  let menu: UIMenu

  final class Coordinator {
    var menu = UIMenu()
  }

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIView(context: Context) -> UIButton {
    let button = UIButton()
    button.accessibilityLabel = "View Options"
    button.showsMenuAsPrimaryAction = true
    button.preferredMenuElementOrder = .fixed
    let current = context.coordinator
    button.menu = UIMenu(identifier: menu.identifier, children: [
      UIDeferredMenuElement.uncached { complete in complete(current.menu.children) }
    ])
    return button
  }

  func updateUIView(_ button: UIButton, context: Context) {
    button.isEnabled = context.environment.isEnabled
    context.coordinator.menu = menu
    // UIKit asks once per visible level. Replacing the whole menu would close the submenus.
    button.contextMenuInteraction?.updateVisibleMenu { visible in
      menu.submenu(visible.identifier) ?? visible
    }
  }
}

private extension UIMenu {
  func submenu(_ id: UIMenu.Identifier) -> UIMenu? {
    if identifier == id { return self }
    for case let child as UIMenu in children {
      if let found = child.submenu(id) { return found }
    }
    return nil
  }
}
