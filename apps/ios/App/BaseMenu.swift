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
            if view.name == current.name { Image(systemName: "checkmark") }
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
    Menu {
      if data.graph != nil {
        Button("Find a Note", action: find)
      } else {
        Menu("Filter") {
          ForEach(data.info.columns.indices, id: \.self) { i in
            let values = Set(data.rows.map { $0.cells[i].text }).sorted()
            Picker(data.info.columns[i].label, selection: $options.filters[i]) {
              Text("All").tag(nil as String?)
              ForEach(values, id: \.self) { value in
                Text(value.isEmpty ? "Empty" : value).tag(Optional(value))
              }
            }.pickerStyle(.menu)
          }
        }
        Menu("Sort By") {
          Button("From File") { options.sort = nil; options.descending = false }
          ForEach(data.info.columns.indices, id: \.self) { i in
            Button {
              options.descending = options.sort == i && !options.descending
              options.sort = i
            } label: {
              let name = data.info.columns[i].label
              if options.sort == i {
                Label(name, systemImage: options.descending ? "arrow.down" : "arrow.up")
              } else { Text(name) }
            }
          }
        }
        if data.view.kind != .kanban {
          Picker("Group By", selection: $options.group) {
            Text("From File").tag(nil as Int?)
            Text("None").tag(Optional(-1))
            keys
          }
          .pickerStyle(.menu)
        }
        Menu("Columns") {
          ForEach(data.info.columns.indices, id: \.self) { i in
            Toggle(data.info.columns[i].label, isOn: Binding(get: { !options.hidden.contains(i) }, set: { visible in
              if visible { options.hidden.remove(i) } else { options.hidden.insert(i) }
            })).disabled(i == data.first)
          }
        }
        if options.active { Button("Reset") { options = BaseOptions() } }
      }
      if writable { Section { Button("Edit the YAML File", action: yaml).menuActionDismissBehavior(.enabled) } }
    } label: {
      Label { Text("View Options") } icon: { PixelIcon(.funnel) }.overlay(alignment: .topTrailing) {
        if options.active {
          Circle().fill(Colors.accent).frame(width: 8, height: 8).offset(x: 4, y: -3)
        }
      }
    }.accessibilityLabel("View Options")
    .menuActionDismissBehavior(data.graph == nil ? .disabled : .enabled)
  }

  private var keys: some View {
    ForEach(data.info.columns.indices, id: \.self) { i in
      Text(data.info.columns[i].label).tag(Optional(i))
    }
  }
}
