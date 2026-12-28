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
        } label: { Label { Text(view.name) } icon: { view.kind.icon.image() } }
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
  let filter: () -> Void
  let find: () -> Void
  let yaml: () -> Void
  let writable: Bool

  var body: some View {
    Menu {
      if data.graph != nil {
        Button("Find a Note", action: find)
      } else {
        Button("Filter", action: filter)
        Picker("Sort By", selection: $options.sort) {
          Text("From File").tag(nil as Int?)
          keys
        }
        if options.sort != nil {
          Toggle("Descending", isOn: $options.descending)
        }
        if data.view.kind != .kanban {
          Picker("Group By", selection: $options.group) {
            Text("From File").tag(nil as Int?)
            Text("None").tag(Optional(-1))
            keys
          }
          .onChange(of: options.group) { options.collapsed.removeAll() }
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
      if writable { Section { Button("Edit the YAML File", action: yaml) } }
    } label: {
      PixelIcon(.funnel).overlay(alignment: .topTrailing) {
        if options.active {
          Circle().fill(Colors.accent).frame(width: 8, height: 8).offset(x: 4, y: -3)
        }
      }
    }.accessibilityLabel("View Options")
  }

  private var keys: some View {
    ForEach(data.info.columns.indices, id: \.self) { i in
      Text(data.info.columns[i].label).tag(Optional(i))
    }
  }
}

struct BaseFilterSheet: View {
  let data: BaseSnapshot
  @Binding var options: BaseOptions
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    NavigationStack {
      Form {
        Picker("Property", selection: $options.filter) {
          Text("All").tag(nil as Int?)
          ForEach(data.info.columns.indices, id: \.self) { i in
            Text(data.info.columns[i].label).tag(Optional(i))
          }
        }
        TextField("Contains", text: $options.value).disabled(options.filter == nil)
        Button("Clear Filter") { options.filter = nil; options.value = ""; dismiss() }
      }
      .navigationTitle("Filter")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { ToolbarItem(placement: .confirmationAction) { Button(role: .confirm) { dismiss() } } }
    }.presentationDetents([.medium, .large])
  }
}
